//! YouTube: tabs, session file and URL rules, taken over from the tube app. No UI in here, so it
//! is unit-tested.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub const HOME: &str = "https://www.youtube.com/";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Tab ids are unique across all windows, so a tab keeps its id when it moves to another window.
pub fn new_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tab {
    #[serde(skip)]
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// Last known playback position in seconds (watch pages only).
    #[serde(default)]
    pub time: f64,
}

impl Tab {
    pub fn new(url: &str) -> Self {
        Tab { id: new_id(), url: url.into(), title: String::new(), time: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Clone)]
pub struct WinSession {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// x, y, width, height in logical pixels.
    pub bounds: Option<[f64; 4]>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Session {
    /// The tabs inside Screenhall's own window.
    #[serde(default)]
    pub host: WinSession,
    /// Tabs dragged out into windows of their own.
    #[serde(default)]
    pub windows: Vec<WinSession>,
    /// Closed tabs and windows, newest first, for "reopen".
    #[serde(default)]
    pub closed: Vec<Closed>,
}

/// A closed window with its tabs, or a single closed tab.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Closed {
    #[serde(flatten)]
    pub saved: WinSession,
    /// Where a single closed tab stood in its list. None: a whole window.
    #[serde(default)]
    pub tab_at: Option<usize>,
    /// None for those closed in an earlier run.
    #[serde(skip)]
    pub at: Option<Instant>,
}

impl Closed {
    pub fn window(saved: WinSession) -> Self {
        Closed { saved, tab_at: None, at: Some(Instant::now()) }
    }

    /// None for a tab with nothing to come back to: YouTube's start page.
    pub fn tab(tab: Tab, at: usize) -> Option<Self> {
        let start = tab.url.starts_with("about:") || tab.url.strip_prefix(HOME).is_some_and(|rest| rest.is_empty() || rest.starts_with(['?', '#']));
        (!start).then(|| Closed { saved: WinSession { tabs: vec![tab], active: 0, bounds: None }, tab_at: Some(at), at: Some(Instant::now()) })
    }
}

/// How many closed tabs, and besides them how many closed windows, are remembered.
pub const MAX_CLOSED: usize = 10;

/// Puts `c` on top. Tabs are closed far more often, so they never push out a window.
pub fn remember(closed: &mut Vec<Closed>, c: Closed) {
    closed.insert(0, c);
    let (mut tabs, mut windows) = (0, 0);
    closed.retain(|c| {
        let n = if c.tab_at.is_some() { &mut tabs } else { &mut windows };
        *n += 1;
        *n <= MAX_CLOSED
    });
}

/// Taskbar "Close all windows" closes the windows one after another within milliseconds.
/// Given the ages in seconds of the closed windows (newest first, None = from an earlier run),
/// returns how many of them belong to that burst and should reopen on the next start.
pub fn burst_len(ages: &[Option<f64>], gap: f64) -> usize {
    let mut prev = 0.0;
    let mut n = 0;
    for age in ages {
        match age {
            Some(a) if a - prev <= gap => {
                prev = *a;
                n += 1;
            }
            _ => break,
        }
    }
    n
}

/// YouTube's quality ids, best first, with the label shown in the settings.
pub const QUALITIES: [(&str, &str); 8] = [
    ("auto", "Auto (YouTube decides)"),
    ("hd2160", "2160p (4K)"),
    ("hd1440", "1440p"),
    ("hd1080", "1080p"),
    ("hd720", "720p"),
    ("large", "480p"),
    ("medium", "360p"),
    ("small", "240p"),
];

pub const SIDEBAR_MIN: f64 = 160.0;
pub const SIDEBAR_MAX: f64 = 480.0;
pub const SIDEBAR_COLLAPSED: f64 = 48.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// 0..=100, applied to every newly started video if `set_volume` is on.
    pub volume: u8,
    /// Off: YouTube keeps the volume it had.
    pub set_volume: bool,
    /// One of the ids in QUALITIES: the best available quality up to this one is chosen.
    pub quality: String,
    pub theater: bool,
    /// Width of the tab list on the left in logical pixels, dragged by its right edge.
    pub width: f64,
    /// The tab list on the left shows only thumbnails.
    pub collapsed: bool,
    /// A tab whose page is created on a video (restored, opened in the background) starts paused.
    pub paused: bool,
    /// The tab list sits at the right of the window instead of the left.
    pub right: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { volume: 100, set_volume: true, quality: "auto".into(), theater: false, width: 240.0, collapsed: false, paused: false, right: false }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.volume = self.volume.min(100);
        if !QUALITIES.iter().any(|(id, _)| *id == self.quality) {
            self.quality = "auto".into();
        }
        self.width = if self.width.is_finite() { self.width.clamp(SIDEBAR_MIN, SIDEBAR_MAX) } else { 240.0 };
        self
    }

    /// Width of the tab list.
    pub fn sidebar(&self) -> f64 {
        if self.collapsed { SIDEBAR_COLLAPSED } else { self.width }
    }
}

pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
    /// Tab opened last in the background from the active tab: the next one goes right after it,
    /// so several middle clicks keep their order, like in browsers.
    last_opened: Option<u64>,
}

impl Tabs {
    pub fn from_saved(s: &WinSession) -> Self {
        let mut list: Vec<Tab> =
            s.tabs.iter().map(|t| Tab { id: new_id(), title: clean_title(&t.title), ..t.clone() }).collect();
        if list.is_empty() {
            list.push(Tab::new(HOME));
        }
        let active = s.active.min(list.len() - 1);
        Tabs { list, active, last_opened: None }
    }

    pub fn with_tab(tab: Tab) -> Self {
        Tabs { list: vec![tab], active: 0, last_opened: None }
    }

    pub fn activate(&mut self, i: usize) {
        self.active = i.min(self.list.len().saturating_sub(1));
        self.last_opened = None;
    }

    /// New tab at the end (the + button); returns its index. Does not activate it.
    pub fn push(&mut self, url: &str) -> usize {
        self.list.push(Tab::new(url));
        self.list.len() - 1
    }

    /// Middle click / Ctrl+click: inserted after the active tab or after the previous background
    /// tab opened from it. Returns the index; the active tab stays active.
    pub fn open_background(&mut self, url: &str) -> usize {
        let after = self.last_opened.and_then(|id| self.index_of(id)).unwrap_or(self.active);
        let tab = Tab::new(url);
        self.last_opened = Some(tab.id);
        let at = after + 1;
        self.list.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        at
    }

    /// Removes tab `i` and returns it. The active tab stays the same if it was another one;
    /// if it was this one, the right neighbour (or the new last tab) becomes active.
    pub fn take(&mut self, i: usize) -> Option<Tab> {
        if i >= self.list.len() {
            return None;
        }
        let tab = self.list.remove(i);
        if i < self.active || (i == self.active && self.active == self.list.len() && self.active > 0) {
            self.active -= 1;
        }
        Some(tab)
    }

    /// A tab dropped in from another window: inserted at `at` and made active.
    pub fn insert(&mut self, tab: Tab, at: usize) -> usize {
        let at = at.min(self.list.len());
        self.list.insert(at, tab);
        self.activate(at);
        at
    }

    /// Moves a tab to another position (drag in the tab bar). The active tab stays the same tab.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.list.len() {
            return;
        }
        let to = to.min(self.list.len() - 1);
        let active_id = self.list[self.active].id;
        let tab = self.list.remove(from);
        self.list.insert(to, tab);
        self.active = self.index_of(active_id).unwrap_or(0);
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }

    pub fn to_saved(&self, bounds: Option<[f64; 4]>) -> WinSession {
        WinSession { tabs: self.list.clone(), active: self.active, bounds }
    }
}

/// The URL a tab loads when it is (re)created: watch pages continue where they stopped.
pub fn resume_url(url: &str, time: f64) -> String {
    if time < 1.0 || !url.contains("/watch?") {
        return url.to_string();
    }
    let (base, query) = url.split_once('?').unwrap();
    let mut parts: Vec<String> = query.split('&').filter(|p| !p.starts_with("t=") && !p.is_empty()).map(String::from).collect();
    parts.push(format!("t={}s", time as u64));
    format!("{base}?{}", parts.join("&"))
}

fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // "https://youtube.com:x@evil.io/" goes to evil.io: refuse any user info.
    if authority.contains('@') {
        return None;
    }
    authority.split(':').next()
}

fn ends(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Hosts that stay inside Screenhall. Everything else opens in the default browser.
pub fn allowed(url: &str) -> bool {
    if url.starts_with("about:") {
        return true;
    }
    let Some(host) = host(url) else { return false };
    // Google sign-in and consent pages hop across google.com and country domains like google.de.
    ends(host, "youtube.com") || ends(host, "youtu.be") || ends(host, "google.com") || google_cc(host)
}

/// google.de, accounts.google.fr, ...: Google's two-letter country domains.
fn google_cc(host: &str) -> bool {
    let mut labels = host.rsplit('.');
    let tld = labels.next().unwrap_or("");
    tld.len() == 2 && tld.bytes().all(|b| b.is_ascii_lowercase()) && labels.next() == Some("google")
}

/// Clipboard text -> YouTube link to open, or None if it is not one.
pub fn youtube_link(text: &str) -> Option<String> {
    let s = text.trim();
    if s.contains(char::is_whitespace) {
        return None;
    }
    let url = if s.starts_with("https://") {
        s.to_string()
    } else if let Some(rest) = s.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        format!("https://{s}")
    };
    let h = host(&url)?;
    (ends(h, "youtube.com") || ends(h, "youtu.be")).then_some(url)
}

/// "(29) Title - YouTube" -> "Title": drops the notification count and the site suffix.
pub fn clean_title(title: &str) -> String {
    let t = title.trim();
    let t = match t.strip_prefix('(').and_then(|r| r.split_once(") ")) {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '+') => rest,
        _ => t,
    };
    t.strip_suffix(" - YouTube").unwrap_or(t).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(n: usize, active: usize) -> Tabs {
        Tabs::from_saved(&WinSession { tabs: (0..n).map(|i| Tab::new(&format!("u{i}"))).collect(), active, bounds: None })
    }
    fn urls(t: &Tabs) -> Vec<&str> {
        t.list.iter().map(|t| t.url.as_str()).collect()
    }

    #[test]
    fn empty_window_gets_home() {
        let t = Tabs::from_saved(&WinSession::default());
        assert_eq!(urls(&t), [HOME]);
    }

    #[test]
    fn ids_are_unique_across_windows() {
        let a = tabs(2, 0);
        let b = tabs(2, 0);
        let mut ids: Vec<u64> = a.list.iter().chain(&b.list).map(|t| t.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn background_tabs_open_in_click_order_after_the_active_tab() {
        let mut t = tabs(3, 1);
        assert_eq!(t.open_background("a"), 2);
        assert_eq!(t.open_background("b"), 3);
        assert_eq!(urls(&t), ["u0", "u1", "a", "b", "u2"]);
        assert_eq!(t.active, 1);
        t.activate(0);
        assert_eq!(t.open_background("c"), 1);
        assert_eq!(t.list[t.active].url, "u0");
    }

    #[test]
    fn plus_appends_at_the_end() {
        let mut t = tabs(2, 0);
        assert_eq!(t.push("n"), 2);
        assert_eq!(t.active, 0);
    }

    #[test]
    fn taking_the_active_tab_activates_right_neighbour_or_last() {
        let mut t = tabs(3, 1);
        assert_eq!(t.take(1).unwrap().url, "u1");
        assert_eq!(t.list[t.active].url, "u2");
        let mut t = tabs(3, 2);
        t.take(2);
        assert_eq!(t.list[t.active].url, "u1");
    }

    #[test]
    fn taking_another_tab_keeps_the_active_one() {
        let mut t = tabs(3, 2);
        t.take(0);
        assert_eq!(t.list[t.active].url, "u2");
        let mut t = tabs(3, 0);
        t.take(2);
        assert_eq!(t.list[t.active].url, "u0");
    }

    #[test]
    fn taking_the_only_tab_leaves_an_empty_list() {
        let mut t = tabs(1, 0);
        assert!(t.take(0).is_some());
        assert!(t.list.is_empty());
    }

    #[test]
    fn moving_keeps_the_active_tab() {
        let mut t = tabs(4, 1);
        t.move_tab(0, 3);
        assert_eq!(urls(&t), ["u1", "u2", "u3", "u0"]);
        assert_eq!(t.list[t.active].url, "u1");
        t.move_tab(0, 99);
        assert_eq!(urls(&t), ["u2", "u3", "u0", "u1"]);
        assert_eq!(t.list[t.active].url, "u1");
    }

    #[test]
    fn resume_url_sets_or_replaces_time() {
        assert_eq!(resume_url("https://www.youtube.com/watch?v=a", 90.7), "https://www.youtube.com/watch?v=a&t=90s");
        assert_eq!(resume_url("https://www.youtube.com/watch?v=a&t=5s&list=x", 12.0), "https://www.youtube.com/watch?v=a&list=x&t=12s");
        assert_eq!(resume_url("https://www.youtube.com/watch?v=a", 0.4), "https://www.youtube.com/watch?v=a");
        assert_eq!(resume_url(HOME, 50.0), HOME);
    }

    #[test]
    fn only_youtube_and_google_stay_inside() {
        for ok in [HOME, "https://m.youtube.com/x", "https://youtu.be/a", "https://accounts.google.com/x", "https://www.google.de/x", "about:blank"] {
            assert!(allowed(ok), "{ok}");
        }
        for no in ["https://example.com/", "http://www.youtube.com/", "https://youtube.com.evil.io/", "https://notyoutube.com/", "javascript:alert(1)",
            "https://www.youtube.com:x@evil.io/", "https://youtube.com@evil.io/", "https://google.evil/", "https://google.co.evil.io/"] {
            assert!(!allowed(no), "{no}");
        }
    }

    #[test]
    fn clipboard_links() {
        assert_eq!(youtube_link(" https://youtu.be/abc \n").as_deref(), Some("https://youtu.be/abc"));
        assert_eq!(youtube_link("http://www.youtube.com/watch?v=a").as_deref(), Some("https://www.youtube.com/watch?v=a"));
        assert_eq!(youtube_link("youtube.com/@channel").as_deref(), Some("https://youtube.com/@channel"));
        for no in ["https://example.com/x", "hello world", "", "https://accounts.google.com/", "https://youtube.com.evil.io/", "youtube.com:x@evil.io/"] {
            assert_eq!(youtube_link(no), None, "{no}");
        }
    }

    #[test]
    fn clean_title_drops_count_and_suffix() {
        assert_eq!(clean_title("(29) Rust intro - YouTube"), "Rust intro");
        assert_eq!(clean_title("(9+) YouTube"), "YouTube");
        assert_eq!(clean_title("(Live) Concert - YouTube"), "(Live) Concert");
    }

    #[test]
    fn inserted_tab_becomes_active() {
        let mut t = tabs(2, 0);
        assert_eq!(t.insert(Tab::new("x"), 1), 1);
        assert_eq!(urls(&t), ["u0", "x", "u1"]);
        assert_eq!(t.active, 1);
        assert_eq!(t.insert(Tab::new("y"), 99), 3);
    }

    #[test]
    fn close_burst_counts_quick_successive_closes_only() {
        // closed 0.1 s, 0.3 s and 0.4 s ago: all part of "close all windows"
        assert_eq!(burst_len(&[Some(0.1), Some(0.3), Some(0.4)], 2.0), 3);
        // a window closed a minute earlier is a separate, deliberate close
        assert_eq!(burst_len(&[Some(0.2), Some(60.0)], 2.0), 1);
        // the last window closed alone, long after the previous one
        assert_eq!(burst_len(&[Some(30.0)], 2.0), 0);
        assert_eq!(burst_len(&[None, Some(0.1)], 2.0), 0);
        assert_eq!(burst_len(&[], 2.0), 0);
    }

    #[test]
    fn closed_tabs_never_push_out_a_window() {
        let mut closed = Vec::new();
        remember(&mut closed, Closed::window(WinSession::default()));
        for i in 0..12 {
            remember(&mut closed, Closed::tab(Tab::new(&format!("u{i}")), i).unwrap());
        }
        assert_eq!(closed.len(), MAX_CLOSED + 1);
        assert_eq!((closed[0].saved.tabs[0].url.as_str(), closed[0].tab_at), ("u11", Some(11)));
        assert_eq!(closed[9].saved.tabs[0].url, "u2");
        assert_eq!(closed[10].tab_at, None);
    }

    #[test]
    fn a_closed_start_page_is_not_remembered() {
        for no in [HOME, "https://www.youtube.com/?themeRefresh=1", "about:blank"] {
            assert_eq!(Closed::tab(Tab::new(no), 0), None, "{no}");
        }
        assert!(Closed::tab(Tab::new("https://www.youtube.com/watch?v=a"), 0).is_some());
        assert!(Closed::tab(Tab::new("https://www.youtube.com/@channel"), 0).is_some());
    }

    #[test]
    fn closed_tabs_survive_a_restart_and_old_files_hold_windows() {
        let old: Session = serde_json::from_str(r#"{"closed":[{"tabs":[{"url":"a"}],"active":0,"bounds":null}]}"#).unwrap();
        assert_eq!((old.closed[0].saved.tabs[0].url.as_str(), old.closed[0].tab_at), ("a", None));
        let tab = Tab { time: 90.0, ..Tab::new("b") };
        let s = Session { closed: vec![Closed::tab(tab, 3).unwrap()], ..Default::default() };
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!((back.closed[0].tab_at, back.closed[0].saved.tabs[0].time, back.closed[0].at), (Some(3), 90.0, None));
    }

    #[test]
    fn settings_are_sanitized() {
        let s = Settings { volume: 250, set_volume: false, quality: "hd9999".into(), theater: true, width: 9000.0, collapsed: true, paused: true, right: true }.sanitized();
        assert_eq!((s.volume, s.set_volume, s.quality.as_str(), s.theater), (100, false, "auto", true));
        assert_eq!(s.sidebar(), SIDEBAR_COLLAPSED);
        let open = Settings { collapsed: false, ..s };
        assert_eq!(open.sidebar(), SIDEBAR_MAX);
        assert_eq!(Settings { width: f64::NAN, ..open.clone() }.sanitized().width, 240.0);
        assert_eq!(Settings { width: 10.0, ..open }.sanitized().width, SIDEBAR_MIN);
        let partial: Settings = serde_json::from_str(r#"{"quality":"hd1440"}"#).unwrap();
        // A settings file from before the switch keeps setting the volume.
        assert_eq!((partial.volume, partial.set_volume, partial.quality.as_str()), (100, true, "hd1440"));
    }
}
