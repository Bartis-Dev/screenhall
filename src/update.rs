//! Updates from this repo's GitHub releases (taken over from the tube app; reel has the same).
//!
//! The newest version comes from the redirect of `<repo>/releases/latest` (no API, no rate
//! limit); downloads use the curl.exe that ships with Windows 10 1803 and later. An installed
//! copy (Inno Setup's unins000.exe next to the exe) runs the new setup, a portable exe replaces
//! itself and starts again.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::arrive::{self, Signal};
use crate::setup::{self, Swap};
use crate::{BG, Ev, Shared, Target, fill};
use tao::dpi::PhysicalPosition;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Theme, Window, WindowBuilder};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

/// Name of the exe and of the release files.
pub const APP: &str = env!("CARGO_PKG_NAME");
const TITLE: &str = "Screenhall";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DOWNLOAD: &str = "Download failed";

fn curl_exe() -> Command {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut curl = Command::new(format!(r"{windir}\System32\curl.exe"));
    curl.args(["-sS", "--connect-timeout", "10"]).creation_flags(CREATE_NO_WINDOW);
    curl
}

fn curl(args: &[&str]) -> Result<String, String> {
    let out = curl_exe()
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run curl.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!("Update check failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The version in the `location: .../releases/tag/v1.2.3` header.
fn tag_from_headers(head: &str) -> Option<String> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if !k.trim().eq_ignore_ascii_case("location") {
            return None;
        }
        Some(v.trim().rsplit_once("/tag/v")?.1.to_string())
    })
}

fn newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parse(latest) > parse(current)
}

/// A newer released version.
#[derive(Clone, Debug)]
pub struct Offer {
    pub version: String,
    /// Its CHANGELOG.md, empty if that could not be read.
    pub changelog: String,
}

/// Asks GitHub for a newer released version.
pub fn check() -> Result<Option<Offer>, String> {
    let latest = tag_from_headers(&curl(&["-I", "-m", "30", &format!("{REPO}/releases/latest")])?).ok_or("No release found")?;
    if !newer(&latest, CURRENT) {
        return Ok(None);
    }
    let changelog = curl(&["-fL", "-m", "30", "--max-filesize", "1000000", &format!("{REPO}/raw/v{latest}/CHANGELOG.md")]).unwrap_or_default();
    Ok(Some(Offer { version: latest, changelog }))
}

/// When Screenhall looks for a new version by itself: at the start and every few hours after it.
pub struct Schedule {
    last: Option<SystemTime>,
    pause: Duration,
}

impl Schedule {
    const PAUSE: Duration = Duration::from_secs(6 * 60 * 60);
    /// After a failed check, for example without a network right after the PC started.
    const RETRY: Duration = Duration::from_secs(15 * 60);

    pub fn new() -> Schedule {
        Schedule { last: None, pause: Self::PAUSE }
    }

    /// Whether it is time to look; if so, the next pause begins. Goes by the clock of the PC, which
    /// goes on in standby. A clock set back must not stop the checks.
    pub fn due(&mut self, now: SystemTime) -> bool {
        let due = self.last.is_none_or(|last| now.duration_since(last).map_or(true, |gone| gone >= self.pause));
        if due {
            *self = Schedule { last: Some(now), pause: Self::PAUSE };
        }
        due
    }

    pub fn failed(&mut self) {
        self.pause = Self::RETRY;
    }
}

/// The window that downloads a new version, in Screenhall's own look, centred on its window.
pub struct Dialog {
    pub window: Window,
    view: WebView,
    pub version: String,
    /// Set when the user cancels the download.
    pub cancel: Arc<AtomicBool>,
}

impl Dialog {
    pub fn new(target: &Target, main: &Window, sh: &Shared, version: &str) -> Dialog {
        let window = WindowBuilder::new()
            .with_owner_window(main.hwnd())
            .with_title(format!("{TITLE} update"))
            .with_theme(Some(Theme::Dark))
            .with_background_color(BG)
            .with_decorations(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_inner_size(arrive::SMALL)
            .build(target)
            .expect("create update window");
        setup::round(&window);
        let info = serde_json::json!({ "mode": "download", "version": version });
        let p = sh.proxy.clone();
        let view = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
            .with_additional_browser_args(&sh.args)
            .with_html(setup::page(&info))
            .with_background_color(BG)
            .with_bounds(fill(&window))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::UpdateDialog(req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&window)
            .expect("create update page");
        // Centred on Screenhall's window.
        let (pos, size, own) = (main.outer_position().unwrap_or_default(), main.outer_size(), window.outer_size());
        let x = pos.x + (size.width as i32 - own.width as i32) / 2;
        let y = pos.y + (size.height as i32 - own.height as i32) / 2;
        window.set_outer_position(PhysicalPosition::new(x, y));
        window.set_visible(true);
        window.set_focus();
        let _ = view.focus();
        Dialog { window, view, version: version.into(), cancel: Arc::default() }
    }

    /// `None`: the size of the download is not known.
    pub fn progress(&self, percent: Option<u8>) {
        let _ = self.view.evaluate_script(&percent.map_or("unknown()".into(), |p| format!("progress({p})")));
    }

    /// The download is there. From here on the window only waits for the one that takes over.
    pub fn installing(&self) {
        let _ = self.view.evaluate_script("loaded()");
    }

    pub fn failed(&self, (title, text): (&str, &str)) {
        let _ = self.view.evaluate_script(&format!("failed({}, {}, 'Try again')", serde_json::json!(title), serde_json::json!(text)));
    }
}

fn installed(exe: &Path) -> bool {
    exe.with_file_name("unins000.exe").exists()
}

/// What the user reads when an update failed: a title and what to do. curl's own words go to the log.
pub fn advice(error: &str) -> (&'static str, &str) {
    match error {
        e if e.starts_with(DOWNLOAD) => ("The download stopped", "Check your internet connection, then try again."),
        e => ("The update did not start", e),
    }
}

/// A downloaded update, ready to replace the running copy.
#[derive(Debug)]
pub struct Staged {
    version: String,
    exe: PathBuf,
    file: PathBuf,
    setup: bool,
}

/// The last content-length of a HEAD request that follows redirects.
fn length(head: &str) -> Option<u64> {
    head.lines().filter_map(|l| l.split_once(':')).filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).last()?.1.trim().parse().ok()
}

/// Downloads the release file. `progress` gets the percent done whenever it changes; a set
/// `cancel` stops the download.
pub fn download(version: &str, progress: impl Fn(Option<u8>), cancel: &AtomicBool) -> Result<Staged, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find {APP}.exe: {e}"))?;
    let setup = installed(&exe);
    let asset = format!("{APP}-{}-{version}.exe", if setup { "setup" } else { "portable" });
    let file = if setup { std::env::temp_dir().join(&asset) } else { exe.with_extension("exe.new") };
    let url = format!("{REPO}/releases/download/v{version}/{asset}");
    // Without a size the bar just moves.
    let total = curl(&["-IL", "-m", "30", &url]).ok().as_deref().and_then(length).filter(|&n| n > 0);
    if total.is_none() {
        progress(None);
    }
    // A stalled download gives up instead of hanging forever.
    let mut child = curl_exe()
        .args(["-fL", "--retry", "2", "--speed-limit", "1024", "--speed-time", "30", "-o"])
        .arg(&file)
        .arg(&url)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run curl.exe: {e}"))?;
    let mut shown = None;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&file);
            return Err("Cancelled".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| format!("{DOWNLOAD}: {e}"))? {
            break status;
        }
        if let Some(total) = total {
            let got = std::fs::metadata(&file).map_or(0, |m| m.len());
            let percent = (got * 100 / total).min(99) as u8;
            if shown != Some(percent) {
                shown = Some(percent);
                progress(Some(percent));
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut err);
        }
        let _ = std::fs::remove_file(&file);
        return Err(format!("{DOWNLOAD}: {}", err.trim()));
    }
    progress(Some(100));
    Ok(Staged { version: version.into(), exe, file, setup })
}

impl Staged {
    /// Lets a copy of this Screenhall take over the update window, which stands at `at`, and do the
    /// rest: this one must be gone before it can be replaced. Quit right after. Blocks until the copy
    /// shows the same picture. If that does not work, the update goes on without a window of ours.
    pub fn hand_over(self, at: [i32; 2]) -> Result<(), String> {
        if self.start_window(at).is_some() { Ok(()) } else { self.launch() }
    }

    fn start_window(&self, at: [i32; 2]) -> Option<()> {
        let pid = std::process::id();
        let dir = arrive::folder(pid);
        std::fs::create_dir_all(&dir).ok()?;
        let copy = dir.join(format!("{APP}.exe"));
        std::fs::copy(std::env::current_exe().ok()?, &copy).ok()?;
        let job = Swap { pid, exe: self.exe.clone(), file: self.file.clone(), setup: self.setup, version: self.version.clone(), at };
        let mut child = Command::new(&copy).arg("--swap").env(setup::SWAP, serde_json::json!(job).to_string()).spawn().ok()?;
        let painted = Signal::new(child.id(), "painted")?;
        for _ in 0..200 {
            if painted.wait(Duration::from_millis(50)) {
                return Some(());
            }
            if !matches!(child.try_wait(), Ok(None)) {
                return None;
            }
        }
        let _ = child.kill();
        None
    }

    /// Starts the new version; the caller must quit right after.
    fn launch(&self) -> Result<(), String> {
        if self.setup {
            // The setup closes what is left of the app and starts it again (/UPDATE=1, see installer.iss).
            Command::new(&self.file)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/UPDATE=1"])
                .spawn()
                .map_err(|e| format!("Cannot start the setup: {e}"))?;
            return Ok(());
        }
        replace(&self.exe, &self.file)?;
        Command::new(&self.exe)
            .env(crate::WAIT_PID, std::process::id().to_string())
            .spawn()
            .map_err(|e| format!("Cannot restart {APP}: {e}"))?;
        Ok(())
    }
}

/// Puts the new portable exe in the place of the old one. A running exe can be renamed, not overwritten.
pub fn replace(exe: &Path, file: &Path) -> Result<(), String> {
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Cannot replace {}: {e}", exe.display()))?;
    if let Err(e) = std::fs::rename(file, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Cannot replace {}: {e}", exe.display()));
    }
    Ok(())
}

/// At start, after wait_for_old: removes the exe a portable copy renamed while updating itself.
pub fn after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_tag_from_the_redirect() {
        let head = "HTTP/1.1 302 Found\r\nLocation: https://github.com/Bartis-Dev/screenhall/releases/tag/v0.10.2\r\n\r\n";
        assert_eq!(tag_from_headers(head).as_deref(), Some("0.10.2"));
        assert_eq!(tag_from_headers("HTTP/1.1 404 Not Found\r\n"), None);
    }

    #[test]
    fn reads_the_size_after_redirects() {
        let head = "HTTP/1.1 302 Found\r\nContent-Length: 0\r\nLocation: x\r\n\r\nHTTP/1.1 200 OK\r\ncontent-length: 4873216\r\n\r\n";
        assert_eq!(length(head), Some(4873216));
        assert_eq!(length("HTTP/1.1 200 OK\r\n"), None);
    }

    #[test]
    fn says_what_to_do_when_an_update_fails() {
        assert_eq!(advice("Download failed: curl: (6) Could not resolve host").0, "The download stopped");
        assert_eq!(advice("Cannot replace x").1, "Cannot replace x");
    }

    #[test]
    fn replaces_a_portable_copy_or_leaves_it() {
        let dir = std::env::temp_dir().join(format!("screenhall-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("s.exe"), dir.join("s.exe.new"));
        std::fs::write(&exe, "old").unwrap();
        assert!(replace(&exe, &new).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old", "still there without a new one");
        std::fs::write(&new, "new").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn looks_at_the_start_and_then_every_few_hours() {
        let start = SystemTime::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let mut s = Schedule::new();
        assert!(s.due(at(0)));
        assert!(!s.due(at(0)) && !s.due(at(359)));
        assert!(s.due(at(360)));
        s.failed();
        assert!(!s.due(at(374)) && s.due(at(375)), "sooner after a failure");
        assert!(!s.due(at(400)), "but only once");
        assert!(s.due(at(10)), "a clock set back");
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.4.0"));
        assert!(!newer("0.4.0", "0.4.0"));
        assert!(!newer("0.3.9", "0.4.0"));
    }
}
