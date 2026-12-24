//! The small note after an update: what the new version brought. Its text is CHANGELOG.md, built
//! into the exe. It sits in the corner of Screenhall's window, never takes the keyboard, and closes
//! by itself.

use crate::{BG, Ev, Shared, Target, fill, float};
use std::path::Path;
use tao::{dpi::LogicalSize, window::Window};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

pub(crate) const NEWS_HTML: &str = include_str!("news.html");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const WIDTH: f64 = 340.0;
/// The page reports the height its text needs, within these bounds.
const HEIGHT: (f64, f64) = (60.0, 320.0);
/// After several skipped versions the note still has to be short.
const MAX_LINES: usize = 5;

fn parts(version: &str) -> Vec<u64> {
    version.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect()
}

/// The lines of every version after `last` up to `current`, newest first; just those of `current`
/// if `last` is not known.
fn lines<'a>(changelog: &'a str, last: Option<&str>, current: &str) -> Vec<&'a str> {
    let (last, current) = (last.map(parts), parts(current));
    let (mut wanted, mut out) = (false, Vec::new());
    for line in changelog.lines() {
        if let Some(version) = line.strip_prefix("## ") {
            let v = parts(version);
            wanted = v == current && last.is_none() || last.as_ref().is_some_and(|l| v > *l && v <= current);
        } else if let Some(text) = line.strip_prefix("- ").filter(|_| wanted) {
            if !out.contains(&text) {
                out.push(text);
            }
        }
    }
    // What was repaired matters less than what is new.
    out.sort_by_key(|&l| l == "Bug fixes");
    out.truncate(MAX_LINES);
    out
}

/// What to show at this start: nothing unless this is the first start of a newer version. The
/// version that ran last is kept in `<data>\last-version`. That start also refreshes the icons.
pub fn pending(data: &Path) -> Vec<&'static str> {
    if last_version(data).as_deref() != Some(crate::update::CURRENT) {
        crate::shortcut::refresh_icons();
    }
    pending_in(data, CHANGELOG, crate::update::CURRENT)
}

fn last_version(data: &Path) -> Option<String> {
    std::fs::read_to_string(data.join("last-version")).ok().map(|v| v.trim().to_string())
}

fn pending_in<'a>(data: &Path, changelog: &'a str, current: &str) -> Vec<&'a str> {
    let file = data.join("last-version");
    let last = last_version(data);
    if last.as_deref() == Some(current) {
        return Vec::new();
    }
    let _ = std::fs::write(&file, current);
    // Versions before 0.1.11 did not keep the file, but they left a session behind. Without one
    // this is a new user, to whom everything is new.
    if last.is_none() && !data.join("session.json").exists() {
        return Vec::new();
    }
    lines(changelog, last.as_deref(), current)
}

pub struct News {
    pub window: Window,
    pub view: WebView,
}

impl News {
    /// Stays hidden until the page reported its height, see `show`.
    pub fn new(target: &Target, main: &Window, sh: &Shared, lines: &[&str]) -> News {
        let window = float::build(target, main, true, "What's new in Screenhall", LogicalSize::new(WIDTH, HEIGHT.0), false);
        let info = serde_json::json!({ "version": crate::update::CURRENT, "lines": lines });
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
        News { window, view }
    }

    pub fn show(&self, main: &Window, height: f64) {
        let size = LogicalSize::new(WIDTH, height.clamp(HEIGHT.0, HEIGHT.1));
        float::place(&self.window, main, size, None, true);
        let _ = self.view.set_bounds(fill(&self.window));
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
        assert!(!lines(CHANGELOG, None, current).is_empty(), "the section for {current} is empty");
        for line in CHANGELOG.lines().filter(|l| l.starts_with("- ")) {
            assert!(line.chars().count() <= 90, "too long for the note: {line}");
        }
    }

    #[test]
    fn collects_skipped_versions_without_repeats() {
        assert_eq!(lines(LOG, Some("0.1.9"), "0.2.0"), ["Big thing", "Small thing", "Bug fixes"]);
        assert_eq!(lines(LOG, Some("0.1.10"), "0.2.0"), ["Big thing", "Bug fixes"]);
        assert_eq!(lines(LOG, None, "0.2.0"), ["Big thing", "Bug fixes"]);
        assert!(lines(LOG, Some("0.3.0"), "0.2.0").is_empty(), "nothing is new after going back");
    }

    #[test]
    fn shows_once_after_an_update_and_never_to_new_users() {
        let dir = std::env::temp_dir().join(format!("screenhall-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(pending_in(&dir, LOG, "0.1.9").is_empty(), "first start ever");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), ["Small thing", "Bug fixes"]);
        assert!(pending_in(&dir, LOG, "0.1.10").is_empty(), "second start");
        // From a version that did not keep the file yet.
        std::fs::remove_file(dir.join("last-version")).unwrap();
        std::fs::write(dir.join("session.json"), "{}").unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), ["Small thing", "Bug fixes"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
