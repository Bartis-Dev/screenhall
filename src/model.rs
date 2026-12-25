//! The decisions Screenhall makes, without any window code, so they can be tested.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What counts as "something is playing" on a service, as opposed to trailers and previews.
/// media.js gets the name of the variant.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Long videos. The browse pages play trailers with sound.
    Film,
    /// Any video with sound.
    Clips,
    /// Any video outside the home page, which previews live channels.
    Live,
    /// YouTube's watch pages.
    Watch,
    Music,
}

pub struct Service {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    /// Domains (with their subdomains) that belong to the service.
    pub hosts: &'static [&'static str],
    /// Logo: an SVG glyph drawn on the tile, or a PNG that covers it.
    pub icon: &'static [u8],
    /// Tile colour behind the icon.
    pub tile: &'static str,
    pub kind: Kind,
    /// In the dock before the user chose anything.
    pub on: bool,
}

macro_rules! icon {
    ($file:literal) => {
        include_bytes!(concat!("../assets/icons/", $file))
    };
}

const fn service(
    id: &'static str,
    name: &'static str,
    url: &'static str,
    hosts: &'static [&'static str],
    icon: &'static [u8],
    tile: &'static str,
    kind: Kind,
    on: bool,
) -> Service {
    Service { id, name, url, hosts, icon, tile, kind, on }
}

use Kind::*;
pub const SERVICES: &[Service] = &[
    service("netflix", "Netflix", "https://www.netflix.com/browse", &["netflix.com"], icon!("netflix.svg"), "#000", Film, true),
    service("prime", "Prime Video", "https://www.primevideo.com/", &["primevideo.com", "amazon.de", "amazon.com"], icon!("prime.png"), "#000", Film, true),
    service("disney", "Disney+", "https://www.disneyplus.com/home", &["disneyplus.com"], icon!("disney.png"), "#000", Film, true),
    service("hbo", "HBO Max", "https://play.hbomax.com/", &["hbomax.com"], icon!("hbo.png"), "#000", Film, true),
    service("crunchyroll", "Crunchyroll", "https://www.crunchyroll.com/", &["crunchyroll.com"], icon!("crunchyroll.svg"), "#fff", Film, true),
    service("twitch", "Twitch", "https://www.twitch.tv/", &["twitch.tv"], icon!("twitch.svg"), "#fff", Live, true),
    service("youtube", "YouTube", "https://www.youtube.com/", &["youtube.com", "youtu.be"], icon!("youtube.svg"), "#fff", Watch, true),
    service("spotify", "Spotify", "https://open.spotify.com/", &["spotify.com"], icon!("spotify.svg"), "#000", Music, true),
    service("appletv", "Apple TV", "https://tv.apple.com/", &["tv.apple.com"], icon!("appletv.png"), "#1d1d1f", Film, false),
    service("paramountplus", "Paramount+", "https://www.paramountplus.com/", &["paramountplus.com"], icon!("paramountplus.svg"), "#fff", Film, false),
    service("wow", "WOW", "https://www.wowtv.de/", &["wowtv.de", "sky.de"], icon!("wow.png"), "#fff", Film, false),
    service("rtl", "RTL+", "https://plus.rtl.de/", &["rtl.de"], icon!("rtl.png"), "#000", Clips, false),
    service("joyn", "Joyn", "https://www.joyn.de/", &["joyn.de"], icon!("joyn.png"), "#000", Clips, false),
    service("dazn", "DAZN", "https://www.dazn.com/", &["dazn.com"], icon!("dazn.png"), "#0c161c", Clips, false),
    service("ard", "ARD Mediathek", "https://www.ardmediathek.de/", &["ardmediathek.de", "ard.de"], icon!("ard.png"), "#fff", Clips, false),
    service("zdf", "ZDF", "https://www.zdf.de/", &["zdf.de"], icon!("zdf.png"), "#141e24", Clips, false),
    service("arte", "ARTE", "https://www.arte.tv/", &["arte.tv"], icon!("arte.svg"), "#fa481c", Clips, false),
    service("plex", "Plex", "https://app.plex.tv/", &["plex.tv"], icon!("plex.png"), "#282a2d", Clips, false),
    service("kick", "Kick", "https://kick.com/", &["kick.com"], icon!("kick.svg"), "#141517", Live, false),
    service("youtubemusic", "YouTube Music", "https://music.youtube.com/", &["youtube.com"], icon!("youtubemusic.png"), "#f03", Music, false),
    service("soundcloud", "SoundCloud", "https://soundcloud.com/discover", &["soundcloud.com"], icon!("soundcloud.png"), "#f50", Music, false),
    service("applemusic", "Apple Music", "https://music.apple.com/", &["apple.com"], icon!("applemusic.png"), "#fff", Music, false),
    service("waipu", "waipu.tv", "https://play.waipu.tv/", &["waipu.tv"], icon!("waipu.svg"), "#fff", Film, false),
    service("zattoo", "Zattoo", "https://zattoo.com/live", &["zattoo.com"], icon!("zattoo.png"), "#000", Film, false),
    service("plutotv", "Pluto TV", "https://pluto.tv/", &["pluto.tv"], icon!("plutotv.png"), "#000", Film, false),
    service("magentatv", "MagentaTV", "https://web.magentatv.de/", &["magentatv.de", "telekom.de", "telekom.com"], icon!("magentatv.png"), "#e20074", Film, false),
    service("magentasport", "MagentaSport", "https://www.magentasport.de/", &["magentasport.de", "telekom.de", "telekom.com"], icon!("magentasport.png"), "#e20074", Film, false),
    // No address of its own: the page loads the server the user enters in its settings.
    service("jellyfin", "Jellyfin", "", &[], icon!("jellyfin.svg"), "#101010", Film, false),
];

/// YouTube is not a single page like the others but the tabs and windows in youtube.rs.
pub fn youtube() -> usize {
    index("youtube").unwrap()
}

pub fn index(id: &str) -> Option<usize> {
    SERVICES.iter().position(|s| s.id == id)
}

/// "Continue with ..." popups that must open as real popups, because they answer their opener.
const SIGN_IN_HOSTS: [&str; 3] = ["accounts.google.com", "appleid.apple.com", "facebook.com"];

#[derive(Debug, PartialEq)]
pub enum Popup {
    SignIn,
    Here,
    External,
}

/// Where a link goes that a page wants to open in a new window.
pub fn popup(service: &Service, url: &str) -> Popup {
    // Sign-in scripts often open an empty window first and navigate it afterwards.
    if url == "about:blank" {
        return Popup::SignIn;
    }
    let Some(host) = host(url) else { return Popup::External };
    if SIGN_IN_HOSTS.iter().any(|d| within(host, d)) {
        Popup::SignIn
    } else if service.hosts.iter().any(|d| within(host, d)) {
        Popup::Here
    } else {
        Popup::External
    }
}

/// A server address as the user typed it ("192.168.1.5:8096", "https://media.example.org/"),
/// cleaned up, or None if it is no web address. Without a scheme it is http, like a home server.
pub fn server(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = text.split_once("://").unwrap_or(("http", text));
    let rest = rest.trim_end_matches('/');
    let authority = rest.split(['/', '?', '#']).next()?;
    // Host and port only: no user info, nothing a browser would read differently.
    let host_char = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    let fine = matches!(scheme, "http" | "https") && !authority.is_empty() && authority.chars().all(host_char);
    fine.then(|| format!("{scheme}://{rest}"))
}

/// "http://host:port" of an address that server() accepted.
pub fn origin(address: &str) -> &str {
    let start = address.find("://").map_or(0, |i| i + 3);
    address[start..].find(['/', '?', '#']).map_or(address, |end| &address[..start + end])
}

fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    Some(host.split(':').next().unwrap_or(host))
}

/// What happens to a service that still plays when the user switches to another one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Away {
    Pip,
    Mini,
    Sound,
    Pause,
}

/// What a music service does when something else starts to play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Others {
    /// Pauses; its mini player stays open.
    #[default]
    Pause,
    /// Plays on alongside.
    Keep,
    /// Pauses and closes its mini player.
    Close,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServiceSettings {
    pub enabled: bool,
    pub away: Away,
    /// Percent.
    pub zoom: u16,
    /// Music services only.
    #[serde(default)]
    pub others: Others,
    /// Services without an address of their own (Jellyfin): the user's server.
    #[serde(default)]
    pub address: String,
}

impl ServiceSettings {
    fn new(s: &Service) -> Self {
        ServiceSettings { enabled: s.on, away: if s.kind == Music { Away::Mini } else { Away::Pip }, zoom: 100, others: Others::Pause, address: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Hardware acceleration. The browser engine reads it once, so a change needs a restart.
    pub gpu: bool,
    pub services: BTreeMap<String, ServiceSettings>,
    pub youtube: crate::yt_model::Settings,
    /// Service ids in dock order; every service of the catalog, enabled or not.
    pub order: Vec<String>,
    pub dock: DockPlace,
    pub float: Floating,
    /// Looks for a new version by itself. Installing it always takes a click.
    pub updates: bool,
}

/// The side of Screenhall's window the dock sits at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockPlace {
    pub edge: Edge,
    /// Centre of the dock along its edge, 0.0 = left or top end, 1.0 = right or bottom end.
    pub at: f64,
}

impl Default for DockPlace {
    fn default() -> Self {
        DockPlace { edge: Edge::Top, at: 0.5 }
    }
}

impl DockPlace {
    /// The edge nearest to a point of the window (logical pixels), and where along it the point is.
    pub fn nearest(x: f64, y: f64, width: f64, height: f64) -> DockPlace {
        let (x, y) = (x.clamp(0.0, width), y.clamp(0.0, height));
        let distances = [(y, Edge::Top), (height - y, Edge::Bottom), (x, Edge::Left), (width - x, Edge::Right)];
        let edge = distances.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        let at = if edge.vertical() { y / height } else { x / width };
        DockPlace { edge, at: if at.is_finite() { at } else { 0.5 } }
    }

    /// The dock's rectangle (x, y, width, height) in the window, for a dock `length` long along
    /// the edge and `depth` deep into the window; it never sticks out of the window.
    pub fn rect(self, length: f64, depth: f64, width: f64, height: f64) -> [f64; 4] {
        let span = if self.edge.vertical() { height } else { width };
        let length = length.min(span);
        let start = (self.at * span - length / 2.0).clamp(0.0, span - length);
        match self.edge {
            Edge::Top => [start, 0.0, length, depth],
            Edge::Bottom => [start, height - depth, length, depth],
            Edge::Left => [0.0, start, depth, length],
            Edge::Right => [width - depth, start, depth, length],
        }
    }
}

/// Where a small window (picture-in-picture or mini player) shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Where {
    /// A window of its own, on top of other apps.
    #[default]
    Window,
    /// Inside Screenhall's window, over the service on screen.
    App,
}

/// The "picture" group is every service with video, the "music" group the music services.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Floating {
    pub picture: Where,
    pub music: Where,
}

impl Floating {
    pub fn of(&self, i: usize) -> Where {
        if SERVICES[i].kind == Music { self.music } else { self.picture }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings { gpu: true, services: BTreeMap::new(), youtube: Default::default(), order: Vec::new(), dock: Default::default(), float: Default::default(), updates: true }
            .sanitized()
    }
}

impl Settings {
    /// Every service gets an entry and every value is in range.
    pub fn sanitized(mut self) -> Self {
        self.services.retain(|id, _| index(id).is_some());
        for s in SERVICES {
            let entry = self.services.entry(s.id.into()).or_insert_with(|| ServiceSettings::new(s));
            entry.zoom = entry.zoom.clamp(50, 200);
            entry.address = server(&entry.address).unwrap_or_default();
            if s.kind == Music && entry.away == Away::Pip {
                entry.away = Away::Mini;
            }
        }
        self.youtube = self.youtube.sanitized();
        let mut order: Vec<String> = Vec::new();
        for id in self.order.iter().map(String::as_str).chain(SERVICES.iter().map(|s| s.id)) {
            if index(id).is_some() && !order.iter().any(|o| o == id) {
                order.push(id.into());
            }
        }
        self.order = order;
        self.dock.at = if self.dock.at.is_finite() { self.dock.at.clamp(0.0, 1.0) } else { 0.5 };
        self
    }

    /// What a new user picked at the first start: just these services in the dock, in this order.
    /// Without a known one (Skip) everything stays as it is.
    pub fn pick(&mut self, ids: &[String]) {
        let picked: Vec<String> = ids.iter().filter(|id| index(id).is_some()).cloned().collect();
        if picked.is_empty() {
            return;
        }
        for (id, s) in &mut self.services {
            s.enabled = picked.contains(id);
        }
        self.order = picked.into_iter().chain(std::mem::take(&mut self.order)).collect();
        *self = std::mem::take(self).sanitized();
    }

    /// The page a service opens with: its own, or the server the user entered for it.
    pub fn address(&self, i: usize) -> Option<String> {
        match SERVICES[i].url {
            "" => server(&self.of(i).address),
            url => Some(url.into()),
        }
    }

    pub fn of(&self, i: usize) -> &ServiceSettings {
        &self.services[SERVICES[i].id]
    }

    /// The services in the dock, in its order.
    pub fn dock(&self) -> Vec<usize> {
        self.order.iter().filter_map(|id| index(id)).filter(|&i| self.of(i).enabled).collect()
    }
}

/// What a page reports about its player (media.js).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    pub playing: bool,
    /// Plays on another device (Spotify Connect). Only the mini player shows it; here it counts as
    /// silent, so the page may sleep and other services need not give way.
    pub elsewhere: bool,
    /// Not just a trailer or preview.
    pub real: bool,
    /// There is a picture to show in the small window.
    pub video: bool,
    pub title: String,
    pub artist: String,
    pub art: String,
    /// Position and length in seconds; length 0 for live streams.
    pub t: f64,
    pub d: f64,
    /// Width divided by height.
    pub aspect: f64,
    pub prev: bool,
    pub next: bool,
    pub seek: bool,
    /// In the user's Liked Songs; None where the service has no such button (all but Spotify).
    pub liked: Option<bool>,
}

impl Media {
    pub fn on(&self) -> bool {
        self.playing && self.real
    }
}

/// What to do with a service that is being left. `shown`: it is the view on screen; a background
/// tab has no picture to show.
pub fn leaving(media: Option<&Media>, away: Away, shown: bool) -> Option<Away> {
    let m = media.filter(|m| m.on())?;
    Some(if away == Away::Pip && !(shown && m.video) { Away::Mini } else { away })
}

/// How long the mouse has to rest at the edge before the dock opens. Without the wait it would
/// pop up whenever the mouse crosses the zone on its way to the title bar or a page's menu.
pub const DWELL: Duration = Duration::from_millis(150);
/// How long the dock stays after the mouse left it.
pub const LINGER: Duration = Duration::from_millis(350);

#[derive(Default)]
pub struct Hover {
    open: bool,
    /// Since when the mouse has been where it would change the state.
    since: Option<Instant>,
}

impl Hover {
    /// Feed one mouse sample. `Some(true)`: open the dock now, `Some(false)`: close it now.
    pub fn step(&mut self, at_edge: bool, over_dock: bool, now: Instant) -> Option<bool> {
        let (pending, wait) = if self.open { (!at_edge && !over_dock, LINGER) } else { (at_edge, DWELL) };
        if !pending {
            self.since = None;
            return None;
        }
        if now.duration_since(*self.since.get_or_insert(now)) < wait {
            return None;
        }
        self.since = None;
        self.open = !self.open;
        Some(self.open)
    }
}

/// How long the handle (the hint that there is a dock) stays after the last mouse movement.
pub const HANDLE_STAY: Duration = Duration::from_secs(6);

/// Decides whether the handle is visible: while the mouse moves over Screenhall, and a while after.
pub struct Handle {
    last: (i32, i32),
    moved: Instant,
}

impl Handle {
    /// Starts visible, so a fresh window shows where the dock is.
    pub fn new(now: Instant) -> Self {
        Handle { last: (0, 0), moved: now }
    }

    pub fn step(&mut self, pos: (i32, i32), inside: bool, now: Instant) -> bool {
        if inside && pos != self.last {
            self.moved = now;
        }
        self.last = pos;
        now.duration_since(self.moved) < HANDLE_STAY
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Id of the service that was on screen.
    pub service: String,
    /// Where the picture-in-picture window was: x and y in pixels, width in logical pixels.
    pub pip: Option<[f64; 3]>,
    /// Where the mini player was.
    pub mini: Option<[f64; 2]>,
    /// Screenhall's window: x, y, width, height in logical pixels; None while maximized.
    pub window: Option<[f64; 4]>,
    pub maximized: bool,
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SCREENHALL_DATA") {
        return PathBuf::from(d);
    }
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("Screenhall")
}

/// Whether nobody has used this data folder yet: no service was ever opened and no setting saved.
/// Closing Screenhall during the onboarding leaves a session.json, but without a service in it.
pub fn first_start(data: &Path, session: &Session) -> bool {
    session.service.is_empty() && !data.join("settings.json").exists()
}

/// Written by the installer for a new user who does not want the search for updates. A `settings.json`
/// would tell `first_start` that this is not a new user, so the wish waits here until there is one.
const UPDATES_OFF: &str = "updates-off";

pub fn load_settings(data: &Path) -> Settings {
    let file = data.join("settings.json");
    let mut settings = load_json::<Settings>(&file).sanitized();
    if !file.exists() && data.join(UPDATES_OFF).exists() {
        settings.updates = false;
    }
    settings
}

/// The user's choice in the installer.
pub fn choose_updates(data: &Path, on: bool) -> std::io::Result<()> {
    let file = data.join("settings.json");
    if file.exists() {
        let mut settings = load_settings(data);
        if settings.updates == on {
            return Ok(());
        }
        settings.updates = on;
        save_json(&file, &settings)
    } else if on {
        let _ = std::fs::remove_file(data.join(UPDATES_OFF)); // mostly not there
        Ok(())
    } else {
        std::fs::write(data.join(UPDATES_OFF), "")
    }
}

pub fn load_json<T: Default + serde::de::DeserializeOwned>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        // Keep the unreadable file: the next save would otherwise overwrite it for good.
        let _ = std::fs::copy(path, path.with_extension("broken.json"));
        T::default()
    })
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: &str) -> &'static Service {
        &SERVICES[index(id).unwrap()]
    }

    fn opened(t0: Instant) -> Hover {
        let mut h = Hover::default();
        h.step(true, false, t0);
        assert_eq!(h.step(true, false, t0 + DWELL), Some(true));
        h
    }

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn passing_through_does_not_open() {
        let (mut h, t) = (Hover::default(), Instant::now());
        assert_eq!(h.step(true, false, t), None);
        assert_eq!(h.step(false, false, t + ms(100)), None);
        assert_eq!(h.step(true, false, t + ms(200)), None);
    }

    #[test]
    fn resting_opens_once() {
        let (mut h, t) = (Hover::default(), Instant::now());
        assert_eq!(h.step(true, false, t), None);
        assert_eq!(h.step(true, false, t + ms(150)), Some(true));
        assert_eq!(h.step(true, false, t + ms(200)), None);
    }

    #[test]
    fn leaving_closes_after_linger() {
        let t0 = Instant::now();
        let (mut h, t) = (opened(t0), t0 + ms(1000));
        assert_eq!(h.step(false, false, t), None);
        assert_eq!(h.step(false, false, t + ms(349)), None);
        assert_eq!(h.step(false, false, t + ms(350)), Some(false));
    }

    #[test]
    fn returning_keeps_it_open() {
        let t0 = Instant::now();
        let (mut h, t) = (opened(t0), t0 + ms(1000));
        assert_eq!(h.step(false, false, t), None);
        assert_eq!(h.step(false, true, t + ms(300)), None);
        assert_eq!(h.step(false, false, t + ms(400)), None);
        assert_eq!(h.step(false, false, t + ms(700)), None);
    }

    #[test]
    fn handle_fades_without_movement_inside() {
        let t = Instant::now();
        let mut h = Handle::new(t);
        assert!(h.step((5, 5), true, t + ms(1000)));
        assert!(h.step((5, 5), true, t + ms(6999)), "6 s count from the last movement");
        assert!(!h.step((5, 5), true, t + ms(7000)), "resting inside fades");
        assert!(!h.step((900, 5), false, t + ms(8000)), "moving outside does not bring it back");
        assert!(!h.step((900, 5), true, t + ms(8050)), "a window appearing under a resting mouse neither");
        assert!(h.step((6, 5), true, t + ms(9000)));
    }

    #[test]
    fn popup_rules() {
        let (spotify, netflix) = (service("spotify"), service("netflix"));
        assert_eq!(popup(spotify, "https://accounts.google.com/o/oauth2"), Popup::SignIn);
        assert_eq!(popup(spotify, "https://appleid.apple.com/auth"), Popup::SignIn);
        assert_eq!(popup(netflix, "about:blank"), Popup::SignIn);
        assert_eq!(popup(netflix, "https://www.netflix.com/title/1"), Popup::Here);
        assert_eq!(popup(netflix, "https://notnetflix.com/"), Popup::External);
        assert_eq!(popup(spotify, "https://accounts.google.com.evil.example/"), Popup::External);
        assert_eq!(popup(spotify, "https://accounts.google.com@evil.example/"), Popup::External);
        assert_eq!(popup(spotify, "https://evil.example\\@accounts.google.com/"), Popup::External);
    }

    #[test]
    fn catalog_is_consistent() {
        for (i, s) in SERVICES.iter().enumerate() {
            assert_eq!(index(s.id), Some(i), "{} is listed twice", s.id);
            assert!(s.url.is_empty() || popup(s, s.url) == Popup::Here, "{}: url outside its own hosts", s.id);
            assert!(s.icon.starts_with(b"<svg") || s.icon.starts_with(b"\x89PNG"), "{}", s.id);
        }
    }

    #[test]
    fn server_addresses() {
        assert_eq!(server(" 192.168.1.5:8096/ ").as_deref(), Some("http://192.168.1.5:8096"));
        assert_eq!(server("https://media.example.org/jf/").as_deref(), Some("https://media.example.org/jf"));
        for bad in ["", "   ", "ftp://x", "http://", "https://user@host", "my server", "javascript:alert(1)", "http://a\\b"] {
            assert_eq!(server(bad), None, "{bad}");
        }
        assert_eq!(origin("http://192.168.1.5:8096"), "http://192.168.1.5:8096");
        assert_eq!(origin("https://media.example.org/jf"), "https://media.example.org");
        let mut s = Settings::default().sanitized();
        let jf = index("jellyfin").unwrap();
        assert_eq!(s.address(jf), None);
        s.services.get_mut("jellyfin").unwrap().address = "nas:8096".into();
        assert_eq!(s.clone().sanitized().address(jf).as_deref(), Some("http://nas:8096"));
        s.services.get_mut("jellyfin").unwrap().address = "not a url".into();
        assert_eq!(s.sanitized().address(jf), None);
    }

    #[test]
    fn settings_fill_in_and_clamp() {
        let json = r#"{"services":{"netflix":{"enabled":false,"away":"pause","zoom":900},"spotify":{"enabled":true,"away":"pip","zoom":100},"gone":{"enabled":true,"away":"pip","zoom":100}}}"#;
        let s = serde_json::from_str::<Settings>(json).unwrap().sanitized();
        assert!(s.gpu);
        assert_eq!(s.services.len(), SERVICES.len());
        assert_eq!(s.of(0), &ServiceSettings { enabled: false, away: Away::Pause, zoom: 200, others: Others::Pause, address: String::new() });
        assert_eq!(s.services["spotify"].away, Away::Mini, "music has no picture");
        assert_eq!(s.dock().first(), index("prime").as_ref());
        assert_eq!(Settings::default().dock().len(), 8);
        assert_eq!(s.order.len(), SERVICES.len());

        let json = r#"{"order":["spotify","gone","spotify","twitch"],"dock":{"edge":"left","at":7}}"#;
        let s = serde_json::from_str::<Settings>(json).unwrap().sanitized();
        assert_eq!(&s.order[..3], ["spotify", "twitch", "netflix"], "kept, deduplicated, the rest appended");
        assert_eq!(s.dock().first(), index("spotify").as_ref());
        assert_eq!(s.dock, DockPlace { edge: Edge::Left, at: 1.0 });
    }

    #[test]
    fn picking_services_at_the_first_start() {
        let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut s = Settings::default();
        s.pick(&ids(&["spotify", "gone", "ard", "spotify"]));
        assert_eq!(s.dock(), [index("spotify").unwrap(), index("ard").unwrap()], "just the picked ones, in their order");
        assert_eq!(&s.order[..3], ["spotify", "ard", "netflix"]);
        assert_eq!(s.order.len(), SERVICES.len());
        let mut skipped = Settings::default();
        skipped.pick(&[]);
        assert_eq!(skipped, Settings::default());
        skipped.pick(&ids(&["gone"]));
        assert_eq!(skipped, Settings::default(), "an empty dock would leave nothing to open");
    }

    #[test]
    fn the_installer_sets_the_search_for_updates() {
        let dir = std::env::temp_dir().join(format!("screenhall-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(load_settings(&dir).updates, "on unless somebody turned it off");
        choose_updates(&dir, false).unwrap();
        assert!(!load_settings(&dir).updates);
        assert!(first_start(&dir, &Session::default()), "still a new user");
        choose_updates(&dir, true).unwrap();
        assert!(load_settings(&dir).updates, "installed again with the tick");
        choose_updates(&dir, false).unwrap();
        // The onboarding saves the settings; from then on they count.
        save_json(&dir.join("settings.json"), &Settings { gpu: false, ..Default::default() }).unwrap();
        assert!(load_settings(&dir).updates);
        choose_updates(&dir, false).unwrap();
        let settings = load_settings(&dir);
        assert!(!settings.updates && !settings.gpu, "the rest stays");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn first_start_only_for_new_users() {
        let dir = std::env::temp_dir().join(format!("screenhall-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let used = Session { service: "netflix".into(), ..Default::default() };
        assert!(first_start(&dir, &Session::default()), "nothing there, or closed during the onboarding");
        assert!(!first_start(&dir, &used), "a user from before the onboarding who never changed a setting");
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        assert!(!first_start(&dir, &Session::default()), "settings saved, session lost");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dock_place() {
        assert_eq!(DockPlace::nearest(500.0, 3.0, 1000.0, 600.0), DockPlace { edge: Edge::Top, at: 0.5 });
        assert_eq!(DockPlace::nearest(990.0, 150.0, 1000.0, 600.0), DockPlace { edge: Edge::Right, at: 0.25 });
        assert_eq!(DockPlace::nearest(-50.0, 900.0, 1000.0, 600.0).edge, Edge::Bottom, "outside the window");
        let left = DockPlace { edge: Edge::Left, at: 0.0 };
        assert_eq!(left.rect(200.0, 160.0, 1000.0, 600.0), [0.0, 0.0, 160.0, 200.0], "stays inside");
        let bottom = DockPlace { edge: Edge::Bottom, at: 0.5 };
        assert_eq!(bottom.rect(2000.0, 160.0, 1000.0, 600.0), [0.0, 440.0, 1000.0, 160.0], "too long: window width");
        assert_eq!(DockPlace { edge: Edge::Right, at: 0.5 }.rect(200.0, 160.0, 1000.0, 600.0), [840.0, 200.0, 160.0, 200.0]);
    }

    #[test]
    fn leaving_rules() {
        let film = Media { playing: true, real: true, video: true, ..Default::default() };
        assert_eq!(leaving(Some(&film), Away::Pip, true), Some(Away::Pip));
        assert_eq!(leaving(Some(&film), Away::Pip, false), Some(Away::Mini), "background tab");
        assert_eq!(leaving(Some(&Media { video: false, ..film.clone() }), Away::Pip, true), Some(Away::Mini));
        assert_eq!(leaving(Some(&film), Away::Pause, true), Some(Away::Pause));
        assert_eq!(leaving(Some(&Media { real: false, ..film.clone() }), Away::Pip, true), None, "trailer");
        assert_eq!(leaving(Some(&Media { playing: false, ..film }), Away::Pip, true), None, "paused");
        assert_eq!(leaving(None, Away::Pip, true), None);
    }
}
