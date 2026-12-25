//! The way from the installer or the update window (setup.rs) into Screenhall. That window starts the
//! new Screenhall and tells it, in an environment variable, where it stands and what it shows. The new
//! Screenhall draws the same scene at the same place, then the window goes and the scene turns into
//! the app: at the first start in the onboarding page, otherwise in a veil over Screenhall's window.

use crate::model::Edge;
use crate::{Ev, Shared, Target, themed};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tao::dpi::LogicalSize;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos};
use windows::core::HSTRING;
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

pub const ENV: &str = "SCREENHALL_ARRIVE";
pub const VEIL_HTML: &str = include_str!("veil.html");
pub const BIG: LogicalSize<f64> = LogicalSize::new(640.0, 440.0);
pub const SMALL: LogicalSize<f64> = LogicalSize::new(480.0, 320.0);
/// How long the new Screenhall waits for the window to go. It never waits for good.
const GO: Duration = Duration::from_secs(4);

/// What the window tells the Screenhall it starts. Another version may have written it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arrive {
    /// The window's process; names its signals and its folder.
    pub pid: u32,
    /// Its left top corner in screen pixels.
    pub at: [i32; 2],
    /// The installer's scene, not the smaller one of an update.
    pub big: bool,
    pub title: String,
    pub text: String,
    /// The user wants Screenhall in the taskbar.
    pub pin: bool,
    /// Whether Screenhall looks for new versions by itself, as chosen in the installer.
    pub updates: Option<bool>,
    /// What is not needed any more: the download, and the folder of the Screenhall before an update.
    pub leftovers: Vec<PathBuf>,
}

/// A named event both processes can set and wait for.
pub struct Signal(HANDLE);

// The handle may be used from any thread.
unsafe impl Send for Signal {}

impl Signal {
    /// `name`: "painted" (an update window shows its scene), "arrived" (the new Screenhall does) or
    /// "gone" (the window that started it went away).
    pub fn new(pid: u32, name: &str) -> Option<Signal> {
        let name = HSTRING::from(format!(r"Local\Screenhall-setup-{pid}-{name}"));
        unsafe { CreateEventW(None, true, false, &name) }.ok().map(Signal)
    }

    pub fn set(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }

    pub fn wait(&self, time: Duration) -> bool {
        unsafe { WaitForSingleObject(self.0, time.as_millis() as u32) }.0 == 0
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Where the window of process `pid` keeps its files: its browser profile, the progress, a copy of the exe.
pub fn folder(pid: u32) -> PathBuf {
    std::env::temp_dir().join("screenhall-setup").join(pid.to_string())
}

/// Only what Screenhall itself puts into the temporary folder may be deleted: its setups and the
/// folders of its windows.
fn ours(path: &Path) -> bool {
    let temp = std::env::temp_dir();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    match path.parent() {
        Some(p) if p == temp => name.starts_with("screenhall-setup-") && name.ends_with(".exe"),
        Some(p) if p == temp.join("screenhall-setup") => name.parse::<u32>().is_ok(),
        _ => false,
    }
}

impl Arrive {
    /// What this process was told, if an installer or update window started it. Child processes must
    /// not see it again.
    pub fn take() -> Option<Arrive> {
        let text = std::env::var(ENV).ok()?;
        unsafe { std::env::remove_var(ENV) };
        serde_json::from_str(&text).ok()
    }

    pub fn size(&self) -> LogicalSize<f64> {
        if self.big { BIG } else { SMALL }
    }

    /// The scene's place in a window whose content starts at `origin` (screen pixels) and has `size`
    /// (logical). Centred if the installer stood elsewhere.
    pub fn place(&self, origin: (i32, i32), size: LogicalSize<f64>, factor: f64) -> (f64, f64) {
        let one = |at: i32, origin: i32, own: f64, whole: f64| {
            let p = (at - origin) as f64 / factor;
            if p >= 0.0 && p + own <= whole { p } else { (whole - own) / 2.0 }
        };
        let own = self.size();
        (one(self.at[0], origin.0, own.width, size.width), one(self.at[1], origin.1, own.height, size.height))
    }

    /// The new window's place in screen pixels, so that the scene is in the middle of its content and
    /// where it was. `frame`: what the window is larger than its content, `area`: the screen's free part.
    pub fn around(&self, outer: (i32, i32), title_bar: i32, factor: f64, area: [i32; 4]) -> (i32, i32) {
        let own = self.size();
        let middle = |at: i32, own: f64| at + (own * factor / 2.0).round() as i32;
        let x = middle(self.at[0], own.width) - outer.0 / 2;
        let y = middle(self.at[1], own.height) - (outer.1 + title_bar) / 2;
        (x.min(area[2] - outer.0).max(area[0]), y.min(area[3] - outer.1).max(area[1]))
    }

    /// What the page needs to draw the scene.
    pub fn scene(&self, main: &Window) -> serde_json::Value {
        let (x, y) = self.place(main.inner_position().map(|p| (p.x, p.y)).unwrap_or_default(), crate::logical_size(main), main.scale_factor());
        serde_json::json!({ "x": x, "y": y, "big": self.big, "title": self.title, "text": self.text })
    }

    /// The scene is on screen: the window that started Screenhall may go. `Ev::Arrive` follows.
    pub fn painted(&self, sh: &Shared) {
        let (pid, p) = (self.pid, sh.proxy.clone());
        let mut rest: Vec<PathBuf> = self.leftovers.iter().filter(|f| ours(f)).cloned().chain([folder(pid)]).collect();
        std::thread::spawn(move || {
            let gone = Signal::new(pid, "gone");
            if let Some(s) = Signal::new(pid, "arrived") {
                s.set();
                if let Some(gone) = gone {
                    gone.wait(GO);
                }
            }
            let _ = p.send_event(Ev::Arrive);
            // Its process ends now, but its browser holds on to the files a little longer.
            for _ in 0..6 {
                std::thread::sleep(Duration::from_secs(5));
                rest.retain(|f| f.exists() && std::fs::remove_file(f).or_else(|_| std::fs::remove_dir_all(f)).is_err());
                if rest.is_empty() {
                    break;
                }
            }
        });
    }
}

/// The scene over Screenhall's window after an update, until its lamp is the dock's handle. A
/// transparent window of its own, like the dock's: a page inside the main window could not fade.
pub struct Veil {
    pub window: Window,
    view: WebView,
}

impl Veil {
    /// `handle`: the middle of the dock's handle in logical pixels of the main window.
    pub fn new(target: &Target, main: &Window, sh: &Shared, from: &Arrive, handle: [f64; 2], edge: Edge) -> Option<Veil> {
        let window = WindowBuilder::new()
            .with_title("Screenhall")
            .with_owner_window(main.hwnd())
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_focusable(false)
            .with_visible(false)
            .build(target)
            .ok()?;
        let mut info = from.scene(main);
        info["handle"] = serde_json::json!(handle);
        info["upright"] = edge.vertical().into();
        let p = sh.proxy.clone();
        let html = themed(VEIL_HTML).replace("/*FROM*/ {}", &crate::script_json(&info));
        let veil = Veil {
            view: WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
                .with_additional_browser_args(&sh.args)
                .with_html(html)
                .with_transparent(true)
                .with_focused(false)
                .with_ipc_handler(move |req| {
                    let _ = p.send_event(Ev::Veil(req.body().clone()));
                })
                .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
                .build(&window)
                .ok()?,
            window,
        };
        crate::click_through(&veil.window, true);
        veil.place(main);
        Some(veil)
    }

    pub fn arrive(&self) {
        let _ = self.view.evaluate_script("arrive()");
    }

    /// Covers the content of Screenhall's window.
    pub fn place(&self, main: &Window) {
        let (Ok(at), size) = (main.inner_position(), main.inner_size()) else { return };
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
        let _ = unsafe { SetWindowPos(HWND(self.window.hwnd() as _), None, at.x, at.y, size.width as i32, size.height as i32, flags) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installer(at: [i32; 2]) -> Arrive {
        Arrive { big: true, at, ..Default::default() }
    }

    #[test]
    fn the_scene_stays_where_it_was() {
        let size = LogicalSize::new(1280.0, 760.0);
        assert_eq!(installer([420, 250]).place((100, 90), size, 1.0), (320.0, 160.0));
        assert_eq!(installer([580, 330]).place((100, 90), size, 1.5), (320.0, 160.0));
    }

    #[test]
    fn a_scene_outside_the_window_is_centred() {
        let size = LogicalSize::new(1280.0, 760.0);
        assert_eq!(installer([5000, 250]).place((100, 90), size, 1.0), (320.0, 160.0));
        assert_eq!(installer([90, 700]).place((100, 90), size, 1.0), (320.0, 160.0));
    }

    #[test]
    fn the_app_opens_around_the_installer() {
        let screen = [0, 0, 1920, 1040];
        // Content 1280x760 with a frame of 8 at the sides and below and a title bar of 31.
        let (x, y) = installer([640, 300]).around((1296, 799), 23, 1.0, screen);
        assert_eq!((x + 8, y + 31), (640 - 320, 300 - 160), "the scene is in the middle");
        assert_eq!(installer([0, 0]).around((1296, 799), 23, 1.0, screen), (0, 0), "but the window stays on the screen");
        assert_eq!(installer([1400, 700]).around((1296, 799), 23, 1.0, screen), (1920 - 1296, 1040 - 799));
    }

    #[test]
    fn understands_other_versions() {
        let from: Arrive = serde_json::from_str(r#"{"pid":7,"big":true,"later":1}"#).unwrap();
        assert_eq!(from, Arrive { pid: 7, big: true, ..Default::default() });
    }

    #[test]
    fn deletes_only_its_own_files() {
        let temp = std::env::temp_dir();
        assert!(ours(&temp.join("screenhall-setup-0.1.14.exe")) && ours(&folder(12)));
        for other in [temp.clone(), temp.join("screenhall-setup"), temp.join("other.exe"), temp.join(r"screenhall-setup\..\x"), r"C:\screenhall-setup-1.exe".into()] {
            assert!(!ours(&other), "{}", other.display());
        }
    }

    #[test]
    fn signals_reach_the_other_side() {
        let pid = std::process::id();
        let (a, b) = (Signal::new(pid, "test").unwrap(), Signal::new(pid, "test").unwrap());
        assert!(!b.wait(Duration::ZERO));
        a.set();
        assert!(b.wait(Duration::ZERO) && b.wait(Duration::ZERO));
    }
}
