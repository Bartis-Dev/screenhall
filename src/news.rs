//! The card after an update: what the new version brought, and every version skipped before it. Its
//! text is CHANGELOG.md, built into the exe. It sits in the corner of Screenhall's window, never
//! takes the keyboard, and stays until the user closes it.

use crate::{BG, Ev, Shared, Target, fill, float};
use serde::Serialize;
use std::path::Path;
use tao::{dpi::LogicalSize, window::Window};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

pub(crate) const NEWS_HTML: &str = include_str!("news.html");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const LOGO: &str = include_str!("../assets/logo.svg");
const WIDTH: f64 = 390.0;
/// The page reports the height its text needs. It gets at least this, and at most what Screenhall's
/// window has room for; then its list scrolls.
const MIN_HEIGHT: f64 = 60.0;

/// The update that just happened.
#[derive(Debug, PartialEq, Serialize)]
pub struct Update<'a> {
    /// The version before, if known.
    from: Option<String>,
    /// Every version since then with its lines, newest first.
    versions: Vec<(&'a str, Vec<&'a str>)>,
}

fn parts(version: &str) -> Vec<u64> {
    version.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect()
}

/// Every version after `last` up to `current` with its lines, newest first; just `current` if `last`
/// is not known.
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
        !lines.is_empty() && last.as_ref().map_or(v == current, |l| v > *l && v <= current)
    });
    out
}

/// What to show at this start: nothing unless this is the first start of a newer version. The
/// version that ran last is kept in `<data>\last-version`.
pub fn pending(data: &Path) -> Option<Update<'static>> {
    pending_in(data, CHANGELOG, crate::update::CURRENT)
}

fn pending_in<'a>(data: &Path, changelog: &'a str, current: &str) -> Option<Update<'a>> {
    let file = data.join("last-version");
    let last = std::fs::read_to_string(&file).ok().map(|v| v.trim().to_string());
    if last.as_deref() == Some(current) {
        return None;
    }
    let _ = std::fs::write(&file, current);
    // Versions before 0.1.11 did not keep the file, but they left a session behind. Without one
    // this is a new user, to whom everything is new.
    if last.is_none() && !data.join("session.json").exists() {
        return None;
    }
    let versions = versions(changelog, last.as_deref(), current);
    (!versions.is_empty()).then_some(Update { from: last, versions })
}

pub struct News {
    pub window: Window,
    pub view: WebView,
    /// What the page asked for, in logical pixels.
    height: f64,
}

impl News {
    /// Stays hidden until the page reported its height, see `show`.
    pub fn new(target: &Target, main: &Window, sh: &Shared, update: &Update) -> News {
        let window = float::build(target, main, true, "What's new in Screenhall", LogicalSize::new(WIDTH, MIN_HEIGHT), false);
        let info = serde_json::json!(update);
        let p = sh.proxy.clone();
        let view = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
            .with_additional_browser_args(&sh.args)
            .with_html(crate::themed(NEWS_HTML).replace("<!--LOGO-->", LOGO).replace("/*INFO*/ {}", &crate::script_json(&info)))
            .with_background_color(BG)
            .with_focused(false)
            .with_bounds(fill(&window))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::News(req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&window)
            .expect("create news");
        News { window, view, height: MIN_HEIGHT }
    }

    pub fn show(&mut self, main: &Window, height: f64) {
        self.height = height.max(MIN_HEIGHT);
        self.place(main);
    }

    /// After Screenhall's window changed its size: the button must not end up outside of it.
    pub fn fit(&self, main: &Window) {
        if self.window.inner_size().height > main.inner_size().height {
            self.place(main);
        }
    }

    fn place(&self, main: &Window) {
        let room = main.inner_size().height as f64 / main.scale_factor() - 2.0 * float::MARGIN;
        let size = LogicalSize::new(WIDTH, self.height.min(room).max(MIN_HEIGHT));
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
        assert!(versions(LOG, Some("0.3.0"), "0.2.0").is_empty(), "nothing is new after going back");
    }

    #[test]
    fn shows_once_after_an_update_and_never_to_new_users() {
        let update = |from: Option<&str>| Some(Update { from: from.map(Into::into), versions: vec![("0.1.10", vec!["Bug fixes", "Small thing"])] });
        let dir = std::env::temp_dir().join(format!("screenhall-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.9"), None, "first start ever");
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(Some("0.1.9")));
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), None, "second start");
        // From a version that did not keep the file yet.
        std::fs::remove_file(dir.join("last-version")).unwrap();
        std::fs::write(dir.join("session.json"), "{}").unwrap();
        assert_eq!(pending_in(&dir, LOG, "0.1.10"), update(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
