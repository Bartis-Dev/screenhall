//! The card with the news of a version and of every version skipped before it. It offers a new version
//! with the CHANGELOG.md of that one. After an update it shows the CHANGELOG.md built into the exe, but
//! only if the user has not read the same in the offer. It sits in the corner of Screenhall's window, never
//! takes the keyboard, and stays until the user closes it.

use crate::model::Edge;
use crate::{BG, Ev, Shared, Target, fill, float};
use serde::Serialize;
use std::path::Path;
use tao::{dpi::LogicalSize, platform::windows::WindowExtWindows, window::Window};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

pub(crate) const NEWS_HTML: &str = include_str!("news.html");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const WIDTH: f64 = 390.0;
/// The page reports the height its text needs. It gets it within these bounds and as far as
/// Screenhall's window has room, with some left for the dock; beyond that its list scrolls.
const MIN_HEIGHT: f64 = 120.0;
const MAX_HEIGHT: f64 = 560.0;
const DOCK_ROOM: f64 = 130.0;
/// The first version that kept `last-version`.
const FIRST_KEPT: &str = "0.1.11";

/// The update that just happened, or the one on offer.
#[derive(Debug, PartialEq, Serialize)]
pub struct Update<'a> {
    /// The version before, if known.
    from: Option<String>,
    /// Every version since then with its lines, newest first.
    versions: Vec<(&'a str, Vec<&'a str>)>,
    /// The version on offer.
    offer: Option<&'a str>,
}

impl<'a> Update<'a> {
    pub fn offered(offer: &'a crate::update::Offer) -> Update<'a> {
        let current = crate::update::CURRENT;
        Update { from: Some(current.into()), versions: versions(&offer.changelog, Some(current), &offer.version), offer: Some(&offer.version) }
    }

    /// Whether there is something to read.
    pub fn has_lines(&self) -> bool {
        !self.versions.is_empty()
    }
}

/// The user has read the news of this version in its offer. Kept in `<data>\offer-seen`.
pub fn seen(data: &Path, version: &str) {
    let _ = std::fs::write(data.join("offer-seen"), version);
}

pub fn was_seen(data: &Path, version: &str) -> bool {
    std::fs::read_to_string(data.join("offer-seen")).is_ok_and(|v| v.trim() == version)
}

fn parts(version: &str) -> Vec<u64> {
    version.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect()
}

/// Every version after `last` up to `current` with its lines, newest first. If `last` is not
/// known, it is older than `FIRST_KEPT`: what came with that one or later is new for sure.
fn versions<'a>(changelog: &'a str, last: Option<&str>, current: &str) -> Vec<(&'a str, Vec<&'a str>)> {
    let (last, current) = (last.map(parts), parts(current));
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in changelog.lines() {
        if let Some(version) = line.strip_prefix("## ") {
            out.push((version.trim(), Vec::new()));
        } else if let (Some(text), Some(section)) = (line.strip_prefix("- "), out.last_mut()) {
            section.1.push(text);
        }
    }
    out.retain(|(version, lines)| {
        let v = parts(version);
        !lines.is_empty() && v <= current && last.as_ref().map_or(v == current || v >= parts(FIRST_KEPT), |l| v > *l)
    });
    out
}

/// What to show at this start: nothing unless a newer version runs than the one whose news the user
/// confirmed last, or read about before the update. That one is kept in `<data>\last-version`; see `confirm`.
/// Until then every start also makes Windows read the icons again.
pub fn pending(data: &Path) -> Option<Update<'static>> {
    let last = std::fs::read_to_string(data.join("last-version"));
    if last.map_or(true, |v| v.trim() != crate::update::CURRENT) {
        crate::shortcut::refresh_icons();
    }
    pending_in(data, CHANGELOG, crate::update::CURRENT)
}

fn pending_in<'a>(data: &Path, changelog: &'a str, current: &str) -> Option<Update<'a>> {
    let file = std::fs::read_to_string(data.join("last-version"));
    // Versions before 0.1.11 did not keep the file, but they left a session behind. Without either
    // this is a new user, to whom everything is new.
    let new_user = file.is_err() && !data.join("session.json").exists();
    let last = file.ok().map(|v| v.trim().to_string()).filter(|v| v.split('.').all(|p| p.parse::<u64>().is_ok()));
    if last.as_deref() == Some(current) {
        return None;
    }
    let versions = if new_user { Vec::new() } else { versions(changelog, last.as_deref(), current) };
    if versions.is_empty() || was_seen(data, current) {
        confirm_in(data, current);
        return None;
    }
    Some(Update { from: last, versions, offer: None })
}

/// The user closed the card. Until then it comes back at the next start, together with the news of
/// any version installed meanwhile.
pub fn confirm(data: &Path) {
    confirm_in(data, crate::update::CURRENT);
}

fn confirm_in(data: &Path, current: &str) {
    let _ = std::fs::write(data.join("last-version"), current);
}

pub struct News {
    pub window: Window,
    pub view: WebView,
    /// What the page asked for, in logical pixels.
    pub height: Option<f64>,
    /// The version on offer, and whether the card lists what it brings.
    pub offer: Option<(String, bool)>,
}

impl News {
    /// Stays hidden until the page reported its height, see `place`.
    pub fn new(target: &Target, main: &Window, sh: &Shared, update: &Update) -> News {
        let window = float::build(target, main, true, "What's new in Screenhall", LogicalSize::new(WIDTH, MIN_HEIGHT), false);
        let info = serde_json::json!(update);
        let p = sh.proxy.clone();
        let view = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
            .with_additional_browser_args(&sh.args)
            .with_html(crate::themed(NEWS_HTML).replace("/*INFO*/ {}", &crate::script_json(&info)))
            .with_background_color(BG)
            .with_focused(false)
            .with_bounds(fill(&window))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::News(req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&window)
            .expect("create news");
        News { window, view, height: None, offer: update.offer.map(|v| (v.into(), update.has_lines())) }
    }

    /// Puts the card into the corner of Screenhall's window that is farthest from the dock.
    pub fn place(&self, main: &Window, dock: Edge) {
        // A minimized window has no size to go by; its owned windows are hidden with it.
        let Some(height) = self.height.filter(|_| !main.is_minimized()) else { return };
        let (f, area) = (main.scale_factor(), float::client(main));
        let px = |v: f64| (v * f).round() as i32;
        let room = (area.bottom - area.top) as f64 / f - float::MARGIN - DOCK_ROOM;
        let (w, h) = (px(WIDTH), px(height.min(room).clamp(MIN_HEIGHT, MAX_HEIGHT)));
        let margin = px(float::MARGIN);
        let x = if dock == Edge::Right { area.left + margin } else { area.right - w - margin };
        let y = if dock == Edge::Bottom { area.top + margin } else { area.bottom - h - margin };
        // Not over a film in fullscreen; it is back afterwards.
        let show = if main.fullscreen().is_some() { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        let _ = unsafe { SetWindowPos(HWND(self.window.hwnd() as _), None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | show) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# T\n- intro\n## 0.3.0\n- Later\n## 0.2.0\n- Bug fixes\n- Big thing\n## 0.1.10\n- Bug fixes\n- Small thing\n## 0.1.9\n- Old\n";

    #[test]
    fn this_version_has_news() {
        let current = crate::update::CURRENT;
        assert!(CHANGELOG.lines().any(|l| l.strip_prefix("## ") == Some(current)), "CHANGELOG.md has no section for {current}");
        assert!(!versions(CHANGELOG, None, current).is_empty(), "the section for {current} is empty");
        for line in CHANGELOG.lines().filter(|l| l.starts_with("- ")) {
            assert!(line.chars().count() <= 90, "too long for the note: {line}");
        }
    }

    #[test]
    fn lists_every_skipped_version() {
        let new = ("0.2.0", vec!["Bug fixes", "Big thing"]);
        let skipped = ("0.1.10", vec!["Bug fixes", "Small thing"]);
        assert_eq!(versions(LOG, Some("0.1.9"), "0.2.0"), [new.clone(), skipped]);
        assert_eq!(versions(LOG, Some("0.1.10"), "0.2.0"), [new.clone()]);
        assert_eq!(versions(LOG, None, "0.2.0"), [new]);
        assert_eq!(versions(LOG, None, "0.3.0").len(), 2, "from before the version was kept");
        assert!(versions(LOG, Some("0.3.0"), "0.2.0").is_empty(), "nothing is new after going back");
    }

    #[test]
    fn offers_what_came_since_this_version() {
        let current = crate::update::CURRENT;
        let offer = |changelog: String| crate::update::Offer { version: "99.0.0".into(), changelog };
        let full = offer(format!("## 99.0.0\n- New\n## 98.0.0\n- Skipped\n## {current}\n- Known\n"));
        assert_eq!(Update::offered(&full).versions, [("99.0.0", vec!["New"]), ("98.0.0", vec!["Skipped"])]);
        assert!(!Update::offered(&offer(String::new())).has_lines(), "the text could not be read");
    }

    #[test]
    fn shows_until_confirmed_after_an_update_and_never_to_new_users() {
        let update = |from: Option<&str>| Some(Update { from: from.map(Into::into), versions: vec![("0.1.10", vec!["Bug fixes", "Small thing"])], offer: None });
        let dir = std::env::temp_dir().join(format!("screenhall-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.9"), None, "first start ever");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(Some("0.1.9")));
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(Some("0.1.9")), "quit without closing the card");
        assert_eq!(pending_in(&dir, LOG, "0.2.0").unwrap().versions.len(), 2, "updated again without closing it");
        confirm_in(&dir, "0.1.10");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), None, "second start");
        assert_eq!(pending_in(&dir, LOG, "0.1.9"), None, "an older version again");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(Some("0.1.9")), "and back");
        std::fs::write(dir.join("last-version"), "gibberish").unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(None), "a broken file");
        std::fs::write(dir.join("last-version"), "0.1.9").unwrap();
        seen(&dir, "0.2.0");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(Some("0.1.9")), "read about another version");
        seen(&dir, "0.1.10");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), None, "read before the update");
        assert_eq!(std::fs::read_to_string(dir.join("last-version")).unwrap(), "0.1.10");
        // From a version that did not keep the file yet.
        std::fs::remove_file(dir.join("offer-seen")).unwrap();
        std::fs::remove_file(dir.join("last-version")).unwrap();
        std::fs::write(dir.join("session.json"), "{}").unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
