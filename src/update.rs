//! Updates from this repo's GitHub releases (taken over from the tube app; reel has the same).
//!
//! The newest version comes from the redirect of `<repo>/releases/latest` (no API, no rate
//! limit); downloads use the curl.exe that ships with Windows 10 1803 and later. An installed
//! copy (Inno Setup's unins000.exe next to the exe) runs the new setup, a portable exe replaces
//! itself and starts again.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{BG, Ev, Shared, Target, fill};
use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Theme, Window, WindowBuilder};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

const DIALOG_HTML: &str = include_str!("update.html");
const LOGO: &str = include_str!("../assets/logo.svg");
const DIALOG: LogicalSize<f64> = LogicalSize::new(420.0, 196.0);

/// Name of the exe and of the release files.
pub const APP: &str = env!("CARGO_PKG_NAME");
const TITLE: &str = "Screenhall";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DAY: u64 = 24 * 60 * 60;

fn curl(args: &[&str]) -> Result<String, String> {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let out = Command::new(format!(r"{windir}\System32\curl.exe"))
        .args(["-sS", "--connect-timeout", "10"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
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

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A newer released version, if there is one. Without `force` it asks GitHub at most once a day
/// (the time of the last check is kept in `<data>\update-check`).
pub fn check(data: &Path, force: bool) -> Result<Option<String>, String> {
    let stamp = data.join("update-check");
    let last = std::fs::read_to_string(&stamp).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    if !force && now().saturating_sub(last) < DAY {
        return Ok(None);
    }
    let latest = tag_from_headers(&curl(&["-I", "-m", "30", &format!("{REPO}/releases/latest")])?).ok_or("No release found")?;
    let _ = std::fs::write(&stamp, now().to_string());
    Ok(newer(&latest, CURRENT).then_some(latest))
}

/// The window that offers a new version, in Screenhall's own look, centred on its window.
pub struct Dialog {
    pub window: Window,
    view: WebView,
    pub version: String,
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
            .with_inner_size(DIALOG)
            .build(target)
            .expect("create update window");
        let info = serde_json::json!({ "version": version, "current": CURRENT });
        let html = DIALOG_HTML.replace("<!--LOGO-->", LOGO).replace("/*INFO*/ {}", &info.to_string());
        let p = sh.proxy.clone();
        let view = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
            .with_additional_browser_args(&sh.args)
            .with_html(html)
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
        Dialog { window, view, version: version.into() }
    }

    pub fn failed(&self, message: &str) {
        let _ = self.view.evaluate_script(&format!("failed({})", serde_json::json!(message)));
    }
}

fn installed(exe: &Path) -> bool {
    exe.with_file_name("unins000.exe").exists()
}

/// A downloaded update, ready to replace the running copy.
pub struct Staged {
    exe: PathBuf,
    file: PathBuf,
    setup: bool,
}

pub fn download(version: &str) -> Result<Staged, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find {APP}.exe: {e}"))?;
    let setup = installed(&exe);
    let asset = format!("{APP}-{}-{version}.exe", if setup { "setup" } else { "portable" });
    let file = if setup { std::env::temp_dir().join(&asset) } else { exe.with_extension("exe.new") };
    let url = format!("{REPO}/releases/download/v{version}/{asset}");
    // A stalled download gives up instead of hanging forever.
    curl(&["-fL", "--retry", "2", "--speed-limit", "1024", "--speed-time", "30", "-o", &file.to_string_lossy(), &url]).inspect_err(|_| {
        let _ = std::fs::remove_file(&file);
    })?;
    Ok(Staged { exe, file, setup })
}

impl Staged {
    /// Starts the new version; the caller must quit right after.
    pub fn launch(self) -> Result<(), String> {
        if self.setup {
            // The setup closes what is left of the app and starts it again (/UPDATE=1, see installer.iss).
            Command::new(&self.file)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/UPDATE=1"])
                .spawn()
                .map_err(|e| format!("Cannot start the setup: {e}"))?;
            return Ok(());
        }
        // A running exe can be renamed, not overwritten.
        let old = self.exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&self.exe, &old).map_err(|e| format!("Cannot replace {}: {e}", self.exe.display()))?;
        if let Err(e) = std::fs::rename(&self.file, &self.exe) {
            let _ = std::fs::rename(&old, &self.exe);
            return Err(format!("Cannot replace {}: {e}", self.exe.display()));
        }
        Command::new(&self.exe)
            .env(crate::WAIT_PID, std::process::id().to_string())
            .spawn()
            .map_err(|e| format!("Cannot restart {APP}: {e}"))?;
        Ok(())
    }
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
    fn compares_versions_numerically() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.4.0"));
        assert!(!newer("0.4.0", "0.4.0"));
        assert!(!newer("0.3.9", "0.4.0"));
    }
}
