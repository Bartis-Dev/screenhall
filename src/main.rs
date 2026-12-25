#![windows_subsystem = "windows"]
// Screenhall: streaming services in one window, one WebView2 per service, with a dock to switch.
// What still plays when the user switches goes into a small window (float.rs); a service that
// does not play is suspended (TrySuspend). YouTube brings its own tabs and windows (youtube.rs).

mod arrive;
mod float;
mod icons;
mod instance;
mod model;
mod news;
mod pin;
mod setup;
mod shortcut;
mod still;
mod update;
mod youtube;
mod yt_model;

use float::{Mini, Pip};
use model::{Away, DockPlace, Edge, Handle, Hover, Kind, Media, Others, Popup, SERVICES, Session, Settings, Where};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Fullscreen, ResizeDirection, Theme, Window, WindowBuilder, WindowId},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, ICoreWebView2_3, ICoreWebView2_8,
};
use webview2_com::{AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler, TrySuspendCompletedHandler};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F11, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WindowFromPoint,
};
use windows::core::{BOOL, Interface};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
use youtube::{Yt, YtEv};

const BG: (u8, u8, u8, u8) = (9, 9, 11, 255);
const PAGE_JS: &str = include_str!("page.js");
const MEDIA_JS: &str = include_str!("media.js");
const DOCK_HTML: &str = include_str!("dock.html");
const SETTINGS_HTML: &str = include_str!("settings.html");
const ONBOARDING_HTML: &str = include_str!("onboarding.html");
const THEME_CSS: &str = include_str!("theme.css");
const SCENE_CSS: &str = include_str!("scene.css");
const LOGO: &str = include_str!("../assets/logo.svg");
const TIP_JS: &str = include_str!("tip.js");

/// A page with the shared design tokens and tooltips at its THEME marker, the installer's scene and
/// buttons at SCENE and the logo at LOGO.
pub fn themed(html: &str) -> String {
    html.replacen("<!--THEME-->", &format!("<style>{THEME_CSS}</style><script>{TIP_JS}</script>"), 1)
        .replacen("<!--SCENE-->", &format!("<style>{SCENE_CSS}</style>"), 1)
        .replacen("<!--LOGO-->", LOGO, 1)
}
/// Set for the process that takes over on "Restart now": wait until this one is gone.
const WAIT_PID: &str = "SCREENHALL_WAIT_PID";
/// Depth of the dock window into Screenhall's window, with room for magnified tiles and the
/// name next to them: below or above at the top and bottom edges, beside them at the sides.
const DOCK_DEPTH: f64 = 160.0;
const DOCK_DEPTH_SIDE: f64 = 260.0;
/// Width the dock needs per tile and besides the tiles, see dock.html.
const DOCK_TILE: f64 = 64.0;
const DOCK_EDGES: f64 = 113.0;
/// The part of the dock window, from its edge, in which the mouse keeps it open.
const DOCK_HOLD: f64 = 110.0;
/// What opens the dock: this zone around the handle (length along the edge, depth) ...
const ZONE: LogicalSize<f64> = LogicalSize::new(360.0, 20.0);
/// ... and the outermost pixels along the dock's whole edge.
const EDGE: f64 = 4.0;
/// Size of the dock window (length, depth) while just the handle shows, so clicks beside it reach the service.
/// A window region would do the same, but it makes a transparent window opaque.
const HANDLE: LogicalSize<f64> = LogicalSize::new(140.0, 24.0);
/// Slightly longer than the slide-out in dock.html.
const DOCK_SLIDE: Duration = Duration::from_millis(300);
const PLAYING_JS: &str = "[...document.querySelectorAll('video,audio')].some(v => !v.paused && !v.ended)";

/// What the dock window shows.
#[derive(Clone, Copy, PartialEq)]
enum Overlay {
    Hidden,
    Handle,
    Open,
}

/// What Screenhall's window shows.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Service(usize),
    Settings,
    /// Picking services at the first start. It ends with its "done" message, not through the dock.
    Onboarding,
}

/// A page that can play something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Src {
    Service(usize),
    /// A YouTube tab.
    Tab(u64),
}

type Target = EventLoopWindowTarget<Ev>;

#[derive(Debug)]
enum Ev {
    /// Time to look at the mouse.
    Mouse,
    /// Time to check whether hidden services still play.
    Tick,
    /// From the dock: a service id, "settings" or "settings:<service id>" for a click, "move" when
    /// the dock is dragged, "order:<ids>" for icons dragged into a new order.
    Dock(String),
    /// The dock finished sliding or fading.
    DockSettled,
    Page(Src, String),
    Settings(String),
    /// From the onboarding: the picked services.
    Onboarding(String),
    /// Something the settings page shows changed elsewhere.
    SettingsChanged,
    Mini(String),
    /// From the card after an update: "height:<pixels>" once it is laid out, or "close".
    News(String),
    Open(usize, String),
    Playing(usize, bool),
    Fullscreen(Src, bool),
    ApplyFullscreen,
    F11(Src),
    Yt(YtEv),
    /// A YouTube tab was closed.
    Gone(u64),
    Focus,
    /// Result of a manual update check, for the settings page.
    UpdateStatus(String),
    /// A newer version, and whether the user asked for it by hand.
    UpdateFound(update::Offer, bool),
    /// The check failed.
    UpdateUnknown,
    /// From the update window: "later", "update", "cancel" or "drag".
    UpdateDialog(String),
    /// Downloading or starting the new version failed.
    UpdateFailed(String),
    /// The percent downloaded; None if the size is not known.
    UpdateProgress(Option<u8>),
    /// The new version is downloaded.
    UpdateStaged(update::Staged),
    /// The window that started this Screenhall is gone: its scene may turn into the app.
    Arrive,
    /// From the veil after an update: "painted" or "done".
    Veil(String),
    /// An update was started: save and quit.
    Quit,
}

/// Messages from the injected scripts (page.js, media.js, yt_page.js). The pages could send them,
/// too, so nothing in here may do more than a click of the user would.
#[derive(Deserialize)]
struct PageMsg {
    key: Option<String>,
    nav: Option<String>,
    /// The page drew the frame the YouTube watchdog asked for.
    frame: Option<u64>,
    /// The page drew in its new width (drawn.js).
    drawn: Option<u64>,
    media: Option<Media>,
    pip: Option<String>,
}

#[derive(Deserialize)]
struct MiniMsg {
    cmd: String,
    value: Option<f64>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum SettingsCmd {
    Save { settings: Settings },
    Reopen { i: usize },
    Shortcut { kind: String, on: bool },
    Reload { id: String },
    Restart,
    Close,
    /// Look for a new version now.
    Update,
    /// What the version on offer brings.
    News,
    /// Update to the version on offer.
    Install,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum OnboardingCmd {
    /// Empty for "Skip".
    Done { services: Vec<String> },
    /// The scene of the installer that started Screenhall is on screen.
    Painted,
}

/// What every part of the app needs to create WebViews.
struct Shared {
    ctx: RefCell<WebContext>,
    /// All WebViews of one profile must have the same browser arguments.
    args: String,
    proxy: EventLoopProxy<Ev>,
    dir: PathBuf,
    settings: RefCell<Settings>,
}

impl Shared {
    fn save_settings(&self, s: &Settings) -> std::io::Result<()> {
        model::save_json(&self.dir.join("settings.json"), s)
    }
}

struct App {
    sh: Rc<Shared>,
    window: Rc<Window>,
    dock_window: Window,
    dock: WebView,
    overlay: Overlay,
    /// The dock follows the mouse until the button is released.
    moving: bool,
    /// Where Screenhall's window was last, so a small window inside it can follow.
    at: (i32, i32),
    hover: Hover,
    handle: Handle,
    /// The services' pages; YouTube's place stays empty.
    views: Vec<Option<WebView>>,
    yt: Yt,
    settings_view: Option<WebView>,
    onboarding_view: Option<WebView>,
    update: Option<update::Dialog>,
    /// A newer version than this one, once it was found.
    available: Option<update::Offer>,
    checks: update::Schedule,
    page: Option<Page>,
    /// Hidden services that still play.
    awake: HashSet<usize>,
    /// Services put to sleep since they were last on screen.
    slept: HashSet<usize>,
    /// Services whose page asked for fullscreen (the player's own button).
    page_fullscreen: HashSet<usize>,
    /// F11.
    fullscreen: bool,
    media: HashMap<Src, Media>,
    /// What was started last. There is only one: starting something pauses what played before.
    now: Option<Src>,
    /// At most one of the two windows is open, and it belongs to `now`.
    pip: Option<Pip>,
    mini: Option<Mini>,
    /// What the last update brought or the next one brings, until the user closes it.
    news: Option<news::News>,
    /// The installer or update window that started this Screenhall, until its scene is gone.
    from: Option<arrive::Arrive>,
    veil: Option<arrive::Veil>,
    /// "Pin to taskbar" from the installer, until Windows has the answer.
    pin: Option<pin::Pin>,
    /// A browse page kept quiet because something else plays.
    muted: Option<usize>,
    session: Session,
    /// Whether this process runs with hardware acceleration.
    gpu: bool,
    quit: bool,
}

fn logical_size(w: &Window) -> LogicalSize<f64> {
    w.inner_size().to_logical(w.scale_factor())
}

fn fill(w: &Window) -> Rect {
    Rect { position: LogicalPosition::new(0.0, 0.0).into(), size: w.inner_size().into() }
}

/// Whether a saved window's title bar would land on a connected monitor.
fn on_screen(target: &Target, x: f64, y: f64) -> bool {
    target.available_monitors().any(|m| {
        let f = m.scale_factor();
        let p = m.position().to_logical::<f64>(f);
        let s = m.size().to_logical::<f64>(f);
        let (cx, cy) = (x + 100.0, y + 15.0);
        cx >= p.x && cx < p.x + s.width && cy >= p.y && cy < p.y + s.height
    })
}

/// JSON that may stand inside a script element.
fn script_json(v: &serde_json::Value) -> String {
    v.to_string().replace('<', "\\u003c")
}

fn media_script(i: usize) -> String {
    let s = &SERVICES[i];
    MEDIA_JS.replace("/*CFG*/ null", &serde_json::json!({ "id": s.id, "name": s.name, "kind": s.kind }).to_string())
}

/// Name, icon and the like of the given services, for the dock and the settings page.
fn describe(services: impl Iterator<Item = usize>) -> serde_json::Value {
    let one = |i: usize| {
        let s = &SERVICES[i];
        serde_json::json!({ "id": s.id, "name": s.name, "kind": s.kind, "tile": s.tile, "icon": icons::url(i), "glyph": icons::glyph(i), "server": s.url.is_empty() })
    };
    services.map(one).collect()
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

fn set_zoom(wv: &WebView, percent: u16) {
    let _ = wv.zoom(percent as f64 / 100.0);
}

/// Freezes a hidden page. Windows trims its memory some seconds later. `what` names it in the log.
fn suspend(wv: &WebView, dir: &Path, what: String) {
    let Ok(core) = wv.webview().cast::<ICoreWebView2_3>() else { return };
    let (controller, c, dir) = (wv.controller(), core.clone(), dir.to_path_buf());
    // The request runs a while. A page shown again meanwhile must not stay asleep: it would ignore
    // clicks and reloads until it is hidden and shown once more.
    let handler = TrySuspendCompletedHandler::create(Box::new(move |err, ok| {
        let mut visible = BOOL::default();
        let shown = unsafe { controller.IsVisible(&mut visible) }.is_ok() && visible.as_bool();
        note(&dir, &format!("{what}: suspended {:?}{}", err.and(Ok(ok)), if shown { ", shown meanwhile: resumed" } else { "" }));
        if shown {
            unsafe { c.Resume()? };
        }
        Ok(())
    }));
    let _ = unsafe { core.TrySuspend(&handler) };
}

/// One line in events.log in the data folder, kept for finding out why a page hung. The file is
/// started anew once it grows past 256 KB; the previous one stays as events.old.log.
pub fn note(dir: &Path, line: &str) {
    use std::io::Write;
    let file = dir.join("events.log");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&file, dir.join("events.old.log"));
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{secs} {} {line}", env!("CARGO_PKG_VERSION"));
    }
}

/// Whether the page can go back and forward.
pub fn history(wv: &WebView) -> (bool, bool) {
    let (core, mut back, mut forward) = (wv.webview(), BOOL::default(), BOOL::default());
    let _ = unsafe { core.CanGoBack(&mut back) };
    let _ = unsafe { core.CanGoForward(&mut forward) };
    (back.as_bool(), forward.as_bool())
}

/// Wakes a page that `suspend` put to sleep; showing it does that too, but not always in time.
fn wake(wv: &WebView) {
    if let Ok(core) = wv.webview().cast::<ICoreWebView2_3>() {
        let _ = unsafe { core.Resume() };
    }
}

/// Runs in a page that slept. Spotify learns over a connection what plays on other devices (Spotify
/// Connect), and after a sleep that connection is stale: buttons still reach the phone, but title and
/// play state stay old. Its page connects anew when the browser reports that it is online again.
fn after_sleep(id: &str) -> Option<&'static str> {
    (id == "spotify").then_some("window.dispatchEvent(new Event('online'))")
}

/// Reports the page's own fullscreen and F11, which WebView2 takes for itself.
fn hook(wv: &WebView, src: Src, proxy: &EventLoopProxy<Ev>) {
    let (p1, p2) = (proxy.clone(), proxy.clone());
    let fullscreen = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(s) = sender {
            let mut on = BOOL::default();
            unsafe { s.ContainsFullScreenElement(&mut on)? };
            let _ = p1.send_event(Ev::Fullscreen(src, on.as_bool()));
        }
        Ok(())
    }));
    let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let (mut key, mut kind) = (0u32, COREWEBVIEW2_KEY_EVENT_KIND::default());
        unsafe {
            args.VirtualKey(&mut key)?;
            args.KeyEventKind(&mut kind)?;
            if key == VK_F11.0 as u32 && kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                args.SetHandled(true)?;
                let _ = p2.send_event(Ev::F11(src));
            }
        }
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        wv.webview().add_ContainsFullScreenElementChanged(&fullscreen, &mut token).expect("fullscreen handler");
        wv.controller().add_AcceleratorKeyPressed(&keys, &mut token).expect("key handler");
    }
}

impl App {
    fn new(target: &Target, sh: Rc<Shared>, from: Option<arrive::Arrive>) -> App {
        let session: Session = model::load_json(&sh.dir.join("session.json"));
        let pin = pin::Pin::new(&sh.dir);
        let mut wb = WindowBuilder::new()
            .with_title("Screenhall")
            .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
            .with_theme(Some(Theme::Dark))
            .with_background_color(BG)
            .with_maximized(session.maximized)
            // A quarter of a 1920x1080 screen, so the window fits into one of its corners.
            .with_min_inner_size(LogicalSize::new(960.0, 540.0));
        wb = match session.window {
            Some([x, y, w, h]) if on_screen(target, x, y) => wb.with_position(LogicalPosition::new(x, y)).with_inner_size(LogicalSize::new(w, h)),
            Some([_, _, w, h]) => wb.with_inner_size(LogicalSize::new(w, h)),
            None => wb.with_inner_size(LogicalSize::new(1280.0, 760.0)),
        };
        // Shown once it is in its place, so that it does not jump.
        let window = wb.with_visible(false).build(target).expect("create window");
        // The first window opens around the installer it comes from.
        if let Some(from) = from.as_ref().filter(|_| session.window.is_none() && !session.maximized) {
            let (outer, inner, f) = (window.outer_size(), window.inner_size(), window.scale_factor());
            let frame = (outer.width - inner.width) as i32 / 2;
            let (x, y) = from.around((outer.width as i32, outer.height as i32), outer.height as i32 - inner.height as i32 - 2 * frame, f, float::screen(&window));
            window.set_outer_position(tao::dpi::PhysicalPosition::new(x, y));
        }
        window.set_visible(true);
        let window = Rc::new(window);
        // A window of its own: a transparent WebView inside the main window would show the
        // window's background, not the service's WebView behind it.
        let dock_window = WindowBuilder::new()
            .with_title("Screenhall dock")
            .with_owner_window(window.hwnd())
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_focusable(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(640.0, DOCK_DEPTH))
            .build(target)
            .expect("create dock window");
        // After "Restart now" the browser process of the old Screenhall may need a moment to go, and
        // until then WebView2 refuses other arguments for the same profile.
        let mut tries = 0;
        let dock = loop {
            let p = sh.proxy.clone();
            let built = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
                .with_additional_browser_args(&sh.args)
                .with_html(
                    themed(DOCK_HTML)
                        .replace("/*SERVICES*/ []", &script_json(&describe(sh.settings.borrow().dock().into_iter())))
                        .replace("/*EDGE*/ \"top\"", &serde_json::json!(sh.settings.borrow().dock.edge).to_string()),
                )
                .with_transparent(true)
                .with_focused(false)
                .with_ipc_handler(move |req| {
                    let _ = p.send_event(Ev::Dock(req.body().clone()));
                })
                .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
                .build(&dock_window);
            match built {
                Ok(wv) => break wv,
                Err(e) if tries == 40 => panic!("create dock: {e}"),
                Err(_) => tries += 1,
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let gpu = sh.settings.borrow().gpu;
        let at = window.outer_position().map(|p| (p.x, p.y)).unwrap_or_default();
        App {
            yt: Yt::new(sh.clone(), window.clone()),
            window,
            dock_window,
            dock,
            overlay: Overlay::Hidden,
            moving: false,
            at,
            hover: Hover::default(),
            handle: Handle::new(Instant::now()),
            views: SERVICES.iter().map(|_| None).collect(),
            settings_view: None,
            onboarding_view: None,
            update: None,
            available: None,
            checks: update::Schedule::new(),
            page: None,
            awake: HashSet::new(),
            slept: HashSet::new(),
            page_fullscreen: HashSet::new(),
            fullscreen: false,
            media: HashMap::new(),
            now: None,
            pip: None,
            mini: None,
            news: None,
            from,
            veil: None,
            pin,
            muted: None,
            session,
            gpu,
            quit: false,
            sh,
        }
    }

    /// The service the app was closed on, or the first one in the dock.
    fn last_page(&self) -> Page {
        let dock = self.sh.settings.borrow().dock();
        let last = model::index(&self.session.service).filter(|i| dock.contains(i));
        last.or(dock.first().copied()).map_or(Page::Settings, Page::Service)
    }

    fn build_view(&mut self, i: usize) {
        let service = &SERVICES[i];
        let address = self.sh.settings.borrow().address(i).unwrap_or_default();
        // A home server (Jellyfin) may speak plain http, but only its own pages may load that way.
        let home = model::origin(&address).to_string() + "/";
        let home = if home.starts_with("http://") { home } else { String::new() };
        let (p1, p2) = (self.sh.proxy.clone(), self.sh.proxy.clone());
        let wv = WebViewBuilder::new_with_web_context(&mut self.sh.ctx.borrow_mut())
            .with_additional_browser_args(&self.sh.args)
            .with_url(&address)
            .with_initialization_script_for_main_only(PAGE_JS, true)
            .with_initialization_script_for_main_only(media_script(i), true)
            .with_background_color(BG)
            .with_bounds(fill(&self.window))
            .with_ipc_handler(move |req| {
                let _ = p1.send_event(Ev::Page(Src::Service(i), req.body().clone()));
            })
            // Sign-in and payment hop across many hosts, so any https page may load. Links into
            // other apps (store, desktop clients) are dropped.
            .with_navigation_handler(move |url| {
                url.starts_with("https://") || url.starts_with("about:") || (!home.is_empty() && (url + "/").starts_with(&home))
            })
            .with_new_window_req_handler(move |url, _| match model::popup(service, &url) {
                Popup::SignIn => NewWindowResponse::Allow,
                Popup::Here => {
                    let _ = p2.send_event(Ev::Open(i, url));
                    NewWindowResponse::Deny
                }
                Popup::External => {
                    open_external(&url);
                    NewWindowResponse::Deny
                }
            })
            .build_as_child(&*self.window)
            .expect("create service view");
        hook(&wv, Src::Service(i), &self.sh.proxy);
        set_zoom(&wv, self.sh.settings.borrow().of(i).zoom);
        self.views[i] = Some(wv);
    }

    fn view(&self, src: Src) -> Option<&WebView> {
        match src {
            Src::Service(i) => self.views[i].as_ref(),
            Src::Tab(id) => self.yt.view(id),
        }
    }

    /// The service in Screenhall's window a page belongs to. YouTube tabs in windows of their own
    /// belong to none: they stay where they are when the user switches.
    fn service_of(&self, src: Src) -> Option<usize> {
        match src {
            Src::Service(i) => Some(i),
            Src::Tab(id) => self.yt.in_host(id).then(model::youtube),
        }
    }

    fn on_screen(&self, src: Src) -> bool {
        match src {
            Src::Service(i) => self.page == Some(Page::Service(i)),
            Src::Tab(id) => self.yt.is_shown(id) && self.yt.floating != Some(id),
        }
    }

    /// Runs one of the commands of media.js.
    fn command(&self, src: Src, name: &str, value: impl serde::Serialize) {
        if let Some(wv) = self.view(src) {
            let _ = wv.evaluate_script(&format!("window.__screenhall?.('{name}', {})", serde_json::to_string(&value).unwrap()));
        }
    }

    fn go(&mut self, target: &Target, to: Page) {
        // Jellyfin before the user entered a server: its settings, where the address goes.
        if let Page::Service(i) = to {
            if self.sh.settings.borrow().address(i).is_none() {
                return self.open_settings(target, Some(SERVICES[i].id));
            }
        }
        if self.page != Some(to) {
            match self.page {
                Some(Page::Service(i)) => self.leave(target, i),
                Some(Page::Settings) => self.settings_view = None,
                Some(Page::Onboarding) => self.onboarding_view = None,
                None => {}
            }
        }
        self.page = Some(to);
        if let Page::Service(i) = to {
            self.close_service(i);
            if i == model::youtube() {
                self.yt.show(target);
            } else {
                if self.views[i].is_none() {
                    self.build_view(i);
                }
                self.awake.remove(&i);
                let wv = self.views[i].as_ref().unwrap();
                let _ = wv.set_bounds(fill(&self.window));
                let _ = wv.set_visible(true);
                wake(wv);
                if self.slept.remove(&i) {
                    if let Some(js) = after_sleep(SERVICES[i].id) {
                        let _ = wv.evaluate_script(js);
                    }
                }
                let _ = wv.focus();
            }
            self.session.service = SERVICES[i].id.into();
            self.save_session();
        }
        self.apply_fullscreen();
        self.update_mute();
        let (id, name) = if let Page::Service(i) = to { (SERVICES[i].id, SERVICES[i].name) } else { ("settings", "Settings") };
        let _ = self.dock.evaluate_script(&format!("setActive('{id}')"));
        // Password managers that type into desktop apps (Bitwarden's Autotype) tell the services
        // apart by the window title.
        self.window.set_title(&format!("{name} - Screenhall"));
    }

    /// Hides a service. What it plays goes into a small window, plays on or stops, as set.
    fn leave(&mut self, target: &Target, i: usize) {
        let youtube = i == model::youtube();
        let shown = if youtube { self.yt.shown().map(Src::Tab) } else { Some(Src::Service(i)) };
        let away = self.sh.settings.borrow().of(i).away;
        let src = self.now.filter(|&s| self.service_of(s) == Some(i));
        let plan = src.and_then(|s| Some((s, model::leaving(self.media.get(&s), away, Some(s) == shown)?)));
        match plan {
            // Before it is hidden, so the picture never stops.
            Some((s, Away::Pip)) => self.open_pip(target, s),
            Some((s, Away::Pause)) => self.command(s, "pause", ()),
            // A trailer would go on talking.
            None => shown.into_iter().filter(|s| self.media.get(s).is_some_and(|m| m.playing)).for_each(|s| self.command(s, "pause", ())),
            _ => {}
        }
        if youtube {
            self.yt.hide();
        } else if self.pip.as_ref().is_none_or(|p| p.src != Src::Service(i)) {
            if let Some(wv) = &self.views[i] {
                let _ = wv.set_visible(false);
                self.awake.insert(i);
                self.poll(i);
            }
        }
        if let Some((s, Away::Mini)) = plan {
            self.open_mini(target, s);
        }
    }

    /// Whether a small window shows or controls `src`. A picture and a mini player of another
    /// service can be open at the same time (music paused or playing on during a video).
    fn shows(&self, src: Src) -> bool {
        self.pip.as_ref().is_some_and(|p| p.src == src) || self.mini.as_ref().is_some_and(|m| m.src == src)
    }

    /// Closes the small windows of `src`.
    fn close_of(&mut self, src: Src) {
        if self.pip.as_ref().is_some_and(|p| p.src == src) {
            self.close_pip();
        }
        if self.mini.as_ref().is_some_and(|m| m.src == src) {
            self.close_mini();
        }
    }

    /// Closes the small windows of service `i`, any of its YouTube tabs included.
    fn close_service(&mut self, i: usize) {
        for src in [self.pip.as_ref().map(|p| p.src), self.mini.as_ref().map(|m| m.src)].into_iter().flatten() {
            if self.service_of(src) == Some(i) {
                self.close_of(src);
            }
        }
    }

    fn open_pip(&mut self, target: &Target, src: Src) {
        self.close_pip();
        self.close_of(src);
        let (Some(i), Some(wv)) = (self.service_of(src), self.view(src)) else { return };
        let aspect = self.media.get(&src).map_or(0.0, |m| m.aspect);
        self.command(src, "pip", true);
        let inside = self.sh.settings.borrow().float.of(i) == Where::App;
        let pip = Pip::new(target, &self.window, inside, src, SERVICES[i].name, aspect, self.session.pip);
        let _ = wv.reparent(pip.window.hwnd());
        let _ = wv.set_bounds(fill(&pip.window));
        if let Src::Tab(id) = src {
            (self.yt.held, self.yt.floating) = (Some(id), Some(id));
        }
        if let Some(m) = &self.mini {
            float::stack(&pip.window, &m.window);
        }
        self.pip = Some(pip);
        self.place_news();
    }

    fn open_mini(&mut self, target: &Target, src: Src) {
        self.close_mini();
        self.close_of(src);
        let Some(i) = self.service_of(src) else { return };
        let inside = self.sh.settings.borrow().float.of(i) == Where::App;
        let mini = Mini::new(target, &self.window, inside, &self.sh, src, &icons::html(i), self.session.mini);
        if let Some(m) = self.media.get(&src) {
            mini.render(m, SERVICES[i].name);
        }
        if let Src::Tab(id) = src {
            self.yt.held = Some(id);
        }
        if let Some(p) = &self.pip {
            float::stack(&mini.window, &p.window);
        }
        self.mini = Some(mini);
        self.place_news();
    }

    fn close_mini(&mut self) {
        self.remember_small();
        if let Some(m) = self.mini.take() {
            if matches!(m.src, Src::Tab(_)) {
                self.yt.held = None;
            }
        }
    }

    /// Closes the picture. Its page goes back into Screenhall's window, hidden.
    fn close_pip(&mut self) {
        self.remember_small();
        if let Some(pip) = self.pip.take() {
            self.command(pip.src, "pip", false);
            match pip.src {
                Src::Tab(_) => self.yt.land(),
                Src::Service(i) => {
                    if let Some(wv) = &self.views[i] {
                        let _ = wv.set_visible(false);
                        let _ = wv.reparent(self.window.hwnd());
                        let _ = wv.set_bounds(fill(&self.window));
                        self.awake.insert(i);
                    }
                }
            }
            if matches!(pip.src, Src::Tab(_)) {
                self.yt.held = None;
            }
        }
    }

    fn remember_small(&mut self) {
        // A place inside Screenhall's window means nothing for the next small window on top.
        if let Some(p) = self.pip.as_ref().filter(|p| !p.inside) {
            self.session.pip = p.spot();
        }
        if let Some(m) = self.mini.as_ref().filter(|m| !m.inside) {
            self.session.mini = m.spot();
        }
        self.save_session();
    }

    /// Size and place of Screenhall's window, unless fullscreen (then the last ones stay).
    fn remember_window(&mut self) {
        let w = &self.window;
        if w.fullscreen().is_some() || w.is_minimized() {
            return;
        }
        self.session.maximized = w.is_maximized();
        if !self.session.maximized {
            let f = w.scale_factor();
            if let (Ok(pos), size) = (w.outer_position(), w.inner_size().to_logical::<f64>(f)) {
                let pos = pos.to_logical::<f64>(f);
                self.session.window = Some([pos.x, pos.y, size.width, size.height]);
            }
        }
    }

    fn save_session(&self) {
        let _ = model::save_json(&self.sh.dir.join("session.json"), &self.session);
    }

    /// A page reports what it plays.
    fn report(&mut self, src: Src, m: Media) {
        let was_on = self.media.get(&src).is_some_and(Media::on);
        // Only a fresh start counts, so a page that is just being paused cannot take over again.
        if m.on() && !was_on && self.now != Some(src) {
            let old = self.now.replace(src);
            // Two YouTube tabs may play at the same time, like in a browser; then the small
            // window stays with the first one.
            if let Some(old) = old.filter(|o| !matches!((o, src), (Src::Tab(_), Src::Tab(_)))) {
                match self.yielding(old, src) {
                    Others::Keep => {}
                    Others::Pause => self.command(old, "pause", ()),
                    Others::Close => {
                        self.close_of(old);
                        self.command(old, "pause", ());
                    }
                }
            }
        }
        if let Some(mini) = self.mini.as_ref().filter(|x| x.src == src) {
            let name = self.service_of(src).map_or("", |i| SERVICES[i].name);
            mini.render(&m, name);
        }
        let on_changed = m.on() != was_on;
        self.media.insert(src, m);
        if on_changed {
            self.update_mute();
        }
    }

    /// What `old` does now that `new` starts to play. Only music gives way gently, as set for it;
    /// a music service set to play on also lets the other play on when it starts itself.
    fn yielding(&self, old: Src, new: Src) -> Others {
        let music = |s: Src| self.service_of(s).filter(|&i| SERVICES[i].kind == Kind::Music).map(|i| self.sh.settings.borrow().of(i).others);
        match (music(old), music(new)) {
            (Some(o), _) => o,
            (None, Some(Others::Keep)) => Others::Keep,
            _ => Others::Close,
        }
    }

    /// While something plays in a small window or in the background, trailers on the browse pages
    /// stay quiet.
    fn update_mute(&mut self) {
        let on = |s: &Src| self.media.get(s).is_some_and(Media::on);
        let elsewhere = self.now.is_some_and(|s| on(&s) && !self.on_screen(s));
        let mute = match self.page {
            Some(Page::Service(i)) if elsewhere && SERVICES[i].kind == Kind::Film && !on(&Src::Service(i)) => Some(i),
            _ => None,
        };
        let before = std::mem::replace(&mut self.muted, mute);
        if before != mute {
            for (i, muted) in [(before, false), (mute, true)] {
                let Some(wv) = i.and_then(|i| self.views[i].as_ref()) else { continue };
                if let Ok(core) = wv.webview().cast::<ICoreWebView2_8>() {
                    let _ = unsafe { core.SetIsMuted(muted) };
                }
            }
        }
    }

    /// A page is gone for good.
    fn forget(&mut self, src: Src) {
        self.close_of(src);
        self.media.remove(&src);
        self.now = self.now.filter(|&s| s != src);
        self.update_mute();
    }

    /// Asks a hidden service whether it still plays; the answer arrives as `Ev::Playing`.
    fn poll(&self, i: usize) {
        let Some(wv) = &self.views[i] else { return };
        // Spotify's player element is not in the page, so the engine's audio state counts too.
        let mut audible = BOOL::default();
        if let Ok(core) = wv.webview().cast::<ICoreWebView2_8>() {
            let _ = unsafe { core.IsDocumentPlayingAudio(&mut audible) };
        }
        let p = self.sh.proxy.clone();
        let _ = wv.evaluate_script_with_callback(PLAYING_JS, move |r| {
            let _ = p.send_event(Ev::Playing(i, audible.as_bool() || r == "true"));
        });
    }

    fn apply_fullscreen(&mut self) {
        let page = match self.page {
            Some(Page::Service(i)) if i == model::youtube() => self.yt.host_fullscreen(),
            Some(Page::Service(i)) => self.page_fullscreen.contains(&i),
            _ => false,
        };
        let on = self.fullscreen || page;
        if on != self.window.fullscreen().is_some() {
            self.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
        }
        let _ = self.dock.evaluate_script(&format!("setFullscreen({on})"));
        self.place_news();
    }

    /// Windows only allows it to the app in front.
    fn ask_to_pin(&mut self) {
        let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if self.onboarding_view.is_some() || self.veil.is_some() || front.0 as isize != self.window.hwnd() {
            return;
        }
        if self.pin.as_mut().is_some_and(pin::Pin::go_on) {
            self.pin = None;
        }
    }

    /// The card with the news in its corner, off the other small windows and in Screenhall's window.
    fn place_news(&self) {
        // Not before the scene of an update has gone.
        let Some(n) = self.news.as_ref().filter(|_| self.veil.is_none()) else { return };
        n.place(&self.window, self.sh.settings.borrow().dock.edge);
        for other in self.pip.iter().map(|p| &p.window).chain(self.mini.iter().map(|m| &m.window)) {
            float::stack(&n.window, other);
        }
        if !self.window.is_minimized() {
            float::follow(&n.window, &self.window, 0, 0);
        }
    }

    /// The dock's fullscreen button: like F11 on the page on screen. Out of a page's own
    /// fullscreen (the player's button) it leaves that one too.
    fn toggle_fullscreen(&mut self) {
        let on = self.window.fullscreen().is_some();
        match self.page {
            // As F11 there: the tab list goes away with it.
            Some(Page::Service(i)) if i == model::youtube() => {
                self.fullscreen = false;
                self.yt.toggle_host_fullscreen();
            }
            Some(Page::Service(i)) => {
                if on && self.page_fullscreen.contains(&i) {
                    if let Some(wv) = &self.views[i] {
                        let _ = wv.evaluate_script("document.fullscreenElement && document.exitFullscreen()");
                    }
                }
                self.fullscreen = !on;
            }
            _ => self.fullscreen = !on,
        }
        self.apply_fullscreen();
    }

    /// The small windows that live inside Screenhall's window.
    fn inner_small(&self) -> impl Iterator<Item = &Window> {
        let pip = self.pip.as_ref().filter(|p| p.inside).map(|p| &p.window);
        pip.into_iter().chain(self.mini.as_ref().filter(|m| m.inside).map(|m| &m.window)).chain(self.news.as_ref().map(|n| &n.window))
    }

    /// Screenhall's window moved: the dock and a small window inside it come along.
    fn moved(&mut self) {
        // Minimizing "moves" the window far off screen; a small window inside must not follow.
        if self.window.is_minimized() {
            return;
        }
        let now = self.window.outer_position().map(|p| (p.x, p.y)).unwrap_or_default();
        let (dx, dy) = (now.0 - self.at.0, now.1 - self.at.1);
        self.at = now;
        for w in self.inner_small() {
            float::follow(w, &self.window, dx, dy);
        }
        if let Some(v) = &self.veil {
            v.place(&self.window);
        }
        self.place_dock();
    }

    fn layout(&self, id: WindowId) {
        if id == self.window.id() {
            self.place_dock();
            for w in self.inner_small() {
                float::follow(w, &self.window, 0, 0);
            }
            self.place_news();
            if let Some(v) = &self.veil {
                v.place(&self.window);
            }
            for (i, wv) in self.views.iter().enumerate() {
                let floats = self.pip.as_ref().is_some_and(|p| p.src == Src::Service(i));
                if let Some(wv) = wv.as_ref().filter(|_| !floats) {
                    let _ = wv.set_bounds(fill(&self.window));
                }
            }
            for wv in [&self.settings_view, &self.onboarding_view].into_iter().flatten() {
                let _ = wv.set_bounds(fill(&self.window));
            }
        } else if let Some(p) = self.pip.as_ref().filter(|p| p.window.id() == id) {
            if let Some(wv) = self.view(p.src) {
                let _ = wv.set_bounds(fill(&p.window));
            }
        } else if let Some(m) = self.mini.as_ref().filter(|m| m.window.id() == id) {
            let _ = m.view.set_bounds(fill(&m.window));
        } else if let Some(n) = self.news.as_ref().filter(|n| n.window.id() == id) {
            let _ = n.view.set_bounds(fill(&n.window));
        }
        self.yt.layout(id);
    }

    /// The dock's length with all its tiles at full size; DockPlace::rect shortens it to the window.
    fn dock_length(&self) -> f64 {
        // The services, then fullscreen and settings.
        let tiles = self.sh.settings.borrow().dock().len() + 2;
        tiles as f64 * DOCK_TILE + DOCK_EDGES
    }

    /// The dock window's rectangle in logical pixels of the main window, for the current state.
    fn dock_rect(&self) -> [f64; 4] {
        let place = self.sh.settings.borrow().dock;
        let size = logical_size(&self.window);
        let (length, depth) = match self.overlay {
            Overlay::Handle => (HANDLE.width, HANDLE.height),
            _ if place.edge.vertical() => (self.dock_length(), DOCK_DEPTH_SIDE),
            _ => (self.dock_length(), DOCK_DEPTH),
        };
        place.rect(length, depth, size.width, size.height)
    }

    fn mouse(&mut self) {
        if let Some(pip) = &mut self.pip {
            pip.settle(self.media.get(&pip.src).map_or(0.0, |m| m.aspect));
        }
        // The onboarding shows a dock of its own.
        if self.page == Some(Page::Onboarding) {
            return;
        }
        let mut p = POINT::default();
        if self.window.is_minimized() || unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        let Ok(origin) = self.window.inner_position() else { return };
        let (size, f) = (self.window.inner_size(), self.window.scale_factor());
        let (x, y) = ((p.x - origin.x) as f64 / f, (p.y - origin.y) as f64 / f);
        let (width, height) = (size.width as f64 / f, size.height as f64 / f);
        if self.moving {
            return self.move_dock(x, y, width, height);
        }
        let place = self.sh.settings.borrow().dock;
        // The mouse measured along the dock's edge and from it into the window.
        let (along, across, span) = match place.edge {
            Edge::Top => (x, y, width),
            Edge::Bottom => (x, height - y, width),
            Edge::Left => (y, x, height),
            Edge::Right => (y, width - x, height),
        };
        let centre = place.at * span;
        let near = |area: LogicalSize<f64>| {
            let half = area.width.min(span) / 2.0;
            across >= 0.0 && across < area.height && (along - centre.clamp(half, span - half)).abs() < half
        };

        let inside = x >= 0.0 && x < width && y >= 0.0 && y < height && {
            // Another app may cover that spot.
            let root = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
            root == HWND(self.window.hwnd() as _) || root == HWND(self.dock_window.hwnd() as _)
        };
        let now = Instant::now();
        let hint = self.handle.step((p.x, p.y), inside, now);
        let open = self.overlay == Overlay::Open;
        let over_dock = open && near(LogicalSize::new(self.dock_length(), DOCK_HOLD));
        // YouTube's tab list lies under a zone at its side; there only the very edge opens the dock.
        let tabs_side = if self.sh.settings.borrow().youtube.right { Edge::Right } else { Edge::Left };
        let tabs_below = place.edge == tabs_side && self.page == Some(Page::Service(model::youtube()));
        let zone = if tabs_below { LogicalSize::new(ZONE.width, EDGE) } else { ZONE };
        let open = self.hover.step(inside && (across < EDGE || near(zone)), over_dock, now).unwrap_or(open);
        self.show_overlay(if open { Overlay::Open } else if hint { Overlay::Handle } else { Overlay::Hidden });
    }

    /// The dock is dragged: it snaps to the edge nearest to the mouse, until the button is released.
    fn move_dock(&mut self, x: f64, y: f64, width: f64, height: f64) {
        let down = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
        // Both buttons, because GetAsyncKeyState sees the physical ones and they may be swapped.
        if !down(VK_LBUTTON) && !down(VK_RBUTTON) {
            self.moving = false;
            let _ = self.sh.save_settings(&self.sh.settings.borrow());
            let _ = self.sh.proxy.send_event(Ev::SettingsChanged);
            self.place_news();
            return;
        }
        let to = DockPlace::nearest(x, y, width, height);
        let old = std::mem::replace(&mut self.sh.settings.borrow_mut().dock, to);
        if old != to {
            self.dock_moved(old.edge);
        }
    }

    /// After the dock's place changed: a new edge also turns the dock's layout.
    fn dock_moved(&self, old: Edge) {
        let edge = self.sh.settings.borrow().dock.edge;
        if edge != old {
            let _ = self.dock.evaluate_script(&format!("setEdge({})", serde_json::json!(edge)));
        }
        self.place_dock();
    }

    /// The dock's icons anew: other services, another order or new logos.
    fn refresh_dock(&self) {
        let dock = self.sh.settings.borrow().dock();
        let _ = self.dock.evaluate_script(&format!("setServices({})", describe(dock.into_iter())));
        self.place_dock();
    }

    /// Icons dragged into a new order; the services not in the dock keep their places behind them.
    fn reorder(&mut self, ids: &str) {
        let mut s = self.sh.settings.borrow_mut();
        let moved: Vec<String> = ids.split(',').filter(|id| model::index(id).is_some()).map(String::from).collect();
        let rest = s.order.iter().filter(|id| !moved.contains(id)).cloned();
        s.order = moved.iter().cloned().chain(rest).collect();
        *s = std::mem::take(&mut *s).sanitized();
        let _ = self.sh.save_settings(&s);
        drop(s);
        self.refresh_dock();
        let _ = self.sh.proxy.send_event(Ev::SettingsChanged);
    }

    fn show_overlay(&mut self, to: Overlay) {
        let from = std::mem::replace(&mut self.overlay, to);
        if from == to {
            return;
        }
        let state = match to {
            Overlay::Hidden => "",
            Overlay::Handle => "hint",
            Overlay::Open => "open",
        };
        let _ = self.dock.evaluate_script(&format!("setState('{state}')"));
        if to == Overlay::Open || from == Overlay::Hidden {
            self.place_dock();
        } else {
            // The window shrinks or goes only after the animation.
            let p = self.sh.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(DOCK_SLIDE);
                let _ = p.send_event(Ev::DockSettled);
            });
        }
    }

    /// Gives the dock window the place, size and visibility its state needs. Not through tao: its
    /// `set_visible` activates the window, and then the player no longer gets any keys.
    fn place_dock(&self) {
        let Ok(origin) = self.window.inner_position() else { return };
        let f = self.window.scale_factor();
        let [x, y, w, h] = self.dock_rect().map(|v| (v * f).round() as i32);
        let show = if self.overlay == Overlay::Hidden { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        // The handle is only a hint: clicks go through it to the page below. The mouse itself is
        // watched with GetCursorPos, which still sees it.
        click_through(&self.dock_window, self.overlay != Overlay::Open);
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | show;
        let _ = unsafe { SetWindowPos(HWND(self.dock_window.hwnd() as _), None, origin.x + x, origin.y + y, w, h, flags) };
    }

    /// Covers the window with the scene of the update window that started this Screenhall.
    fn open_veil(&mut self, target: &Target) {
        let Some(from) = &self.from else { return };
        let (place, size) = (self.sh.settings.borrow().dock, logical_size(&self.window));
        let [x, y, w, h] = place.rect(HANDLE.width, HANDLE.height, size.width, size.height);
        // The handle lies 8 pixels off the edge and is 5 thick, see dock.html.
        let handle = match place.edge {
            Edge::Top => [x + w / 2.0, 10.5],
            Edge::Bottom => [x + w / 2.0, size.height - 10.5],
            Edge::Left => [10.5, y + h / 2.0],
            Edge::Right => [size.width - 10.5, y + h / 2.0],
        };
        self.veil = arrive::Veil::new(target, &self.window, &self.sh, from, handle, place.edge);
    }

    /// The first start: the user picks the services for the dock.
    fn open_onboarding(&mut self) {
        let p = self.sh.proxy.clone();
        let services = script_json(&describe(0..SERVICES.len()));
        let from = self.from.as_ref().map_or("null".into(), |f| script_json(&f.scene(&self.window)));
        let wv = WebViewBuilder::new_with_web_context(&mut self.sh.ctx.borrow_mut())
            .with_additional_browser_args(&self.sh.args)
            .with_html(themed(ONBOARDING_HTML).replace("/*SERVICES*/ []", &services).replace("/*FROM*/ null", &from))
            .with_background_color(BG)
            .with_bounds(fill(&self.window))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Onboarding(req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&*self.window)
            .expect("create onboarding page");
        let _ = wv.focus();
        self.onboarding_view = Some(wv);
        self.page = Some(Page::Onboarding);
    }

    /// Opens the settings page. `tab`: the service whose settings to show.
    fn open_settings(&mut self, target: &Target, tab: Option<&str>) {
        self.go(target, Page::Settings);
        if self.settings_view.is_none() {
            let p = self.sh.proxy.clone();
            let wv = WebViewBuilder::new_with_web_context(&mut self.sh.ctx.borrow_mut())
                .with_additional_browser_args(&self.sh.args)
                .with_html(themed(SETTINGS_HTML))
                .with_background_color(BG)
                .with_bounds(fill(&self.window))
                .with_ipc_handler(move |req| {
                    let _ = p.send_event(Ev::Settings(req.body().clone()));
                })
                .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
                .build_as_child(&*self.window)
                .expect("create settings page");
            self.settings_view = Some(wv);
        }
        self.render_settings(tab.or(Some("general")));
        if let Some(wv) = &self.settings_view {
            let _ = wv.focus();
        }
    }

    /// `tab`: None keeps the one that is open.
    fn render_settings(&self, tab: Option<&str>) {
        let Some(wv) = &self.settings_view else { return };
        let data = serde_json::json!({
            "settings": &*self.sh.settings.borrow(),
            "services": describe(self.sh.settings.borrow().order.iter().filter_map(|id| model::index(id))),
            "qualities": yt_model::QUALITIES,
            "closed": self.yt.closed_windows(),
            "shell": { "startmenu": shortcut::exists("startmenu"), "autostart": shortcut::exists("autostart") },
            "gpu": self.gpu,
            "version": env!("CARGO_PKG_VERSION"),
            "available": self.available.as_ref().map(|o| &o.version),
        });
        let _ = wv.evaluate_script(&format!("render({data}, {})", serde_json::json!(tab)));
    }

    fn settings_cmd(&mut self, target: &Target, cmd: SettingsCmd) {
        match cmd {
            SettingsCmd::Save { settings } => self.change_settings(settings.sanitized()),
            SettingsCmd::Reopen { i } => {
                self.go(target, Page::Service(model::youtube()));
                self.yt.reopen(target, i);
            }
            SettingsCmd::Shortcut { kind, on } => {
                // The page re-renders from the files, so a failed switch flips back.
                let result = shortcut::set(&kind, on);
                self.render_settings(None);
                if let (Err(e), Some(wv)) = (result, &self.settings_view) {
                    let _ = wv.evaluate_script(&format!("showError({})", serde_json::json!(format!("Could not change the entry: {e}"))));
                }
            }
            SettingsCmd::Reload { id } => {
                if let Some(i) = model::index(&id) {
                    self.go(target, Page::Service(i));
                    if i == model::youtube() {
                        self.yt.reload();
                    } else if let (Some(wv), Some(url)) = (&self.views[i], self.sh.settings.borrow().address(i)) {
                        let _ = wv.load_url(&url);
                    }
                }
            }
            SettingsCmd::Restart => {
                if let Ok(exe) = std::env::current_exe() {
                    if std::process::Command::new(exe).env(WAIT_PID, std::process::id().to_string()).spawn().is_ok() {
                        self.quit = true;
                    }
                }
            }
            SettingsCmd::Close => {
                let last = self.last_page();
                self.go(target, last);
            }
            SettingsCmd::Update => {
                let proxy = self.sh.proxy.clone();
                std::thread::spawn(move || run_update(&proxy, true));
            }
            SettingsCmd::News => self.open_offer(target),
            SettingsCmd::Install => self.install(target),
        }
    }

    /// The card that offers the new version, with what it brings.
    fn open_offer(&mut self, target: &Target) {
        let Some(offer) = &self.available else { return };
        let news = news::News::new(target, &self.window, &self.sh, &news::Update::offered(offer));
        self.news = Some(news);
    }

    /// Whether the card should come up by itself: once for each version, and not over other news.
    fn offer_is_new(&self) -> bool {
        self.news.is_none() && self.update.is_none() && self.available.as_ref().is_some_and(|o| !news::was_seen(&self.sh.dir, &o.version))
    }

    /// The user closed the card, or went on with it: it need not come up for this version again.
    fn close_news(&mut self) {
        match self.news.take().map(|n| n.offer) {
            Some(None) => news::confirm(&self.sh.dir),
            Some(Some((version, true))) => news::seen(&self.sh.dir, &version),
            _ => {}
        }
    }

    /// Downloads and installs the version on offer.
    fn install(&mut self, target: &Target) {
        if self.news.as_ref().is_some_and(|n| n.offer.is_some()) {
            self.close_news();
        }
        if let Some(offer) = self.available.as_ref().filter(|_| self.update.is_none()) {
            self.update = Some(update::Dialog::new(target, &self.window, &self.sh, &offer.version));
        }
    }

    fn change_settings(&mut self, new: Settings) {
        if let Err(e) = self.sh.save_settings(&new) {
            if let Some(wv) = &self.settings_view {
                let _ = wv.evaluate_script(&format!("showError({})", serde_json::json!(format!("Could not save the settings: {e}"))));
            }
        }
        let dock = new.dock();
        let old = self.sh.settings.replace(new);
        if old.dock() != dock {
            self.refresh_dock();
        }
        if old.dock != self.sh.settings.borrow().dock {
            self.dock_moved(old.dock.edge);
        }
        for i in 0..SERVICES.len() {
            // A new server address loads when the user opens the service the next time.
            if !dock.contains(&i) || old.of(i).address != self.sh.settings.borrow().of(i).address {
                self.unload(i);
            } else if let Some(wv) = &self.views[i] {
                set_zoom(wv, self.sh.settings.borrow().of(i).zoom);
            }
        }
        if old.youtube != self.sh.settings.borrow().youtube || old.of(model::youtube()) != self.sh.settings.borrow().of(model::youtube()) {
            self.yt.settings_changed();
        }
    }

    /// A service taken out of the dock gives its memory back.
    fn unload(&mut self, i: usize) {
        self.close_service(i);
        if i == model::youtube() {
            self.yt.unload();
        } else if self.views[i].take().is_some() {
            self.awake.remove(&i);
            self.slept.remove(&i);
            self.page_fullscreen.remove(&i);
            self.forget(Src::Service(i));
        }
    }

    fn pip_cmd(&mut self, target: &Target, src: Src, cmd: &str) {
        let Some(pip) = self.pip.as_mut().filter(|p| p.src == src) else { return };
        match cmd {
            "drag" => {
                let _ = pip.window.drag_window();
            }
            "resize" => {
                pip.sizing = true;
                let _ = pip.window.drag_resize_window(ResizeDirection::SouthEast);
            }
            "open" => self.open_src(target, src),
            "sound" => self.open_mini(target, src),
            "close" => {
                self.command(src, "pause", ());
                self.close_pip();
            }
            _ => {}
        }
    }

    /// Back to the service, from a small window.
    fn open_src(&mut self, target: &Target, src: Src) {
        if let Src::Tab(id) = src {
            self.yt.select(id);
        }
        if let Some(i) = self.service_of(src) {
            self.go(target, Page::Service(i));
            self.window.set_minimized(false);
            self.window.set_focus();
        }
    }

    fn mini_cmd(&mut self, target: &Target, msg: MiniMsg) {
        let Some(mini) = &self.mini else { return };
        match msg.cmd.as_str() {
            "drag" => {
                let _ = mini.window.drag_window();
            }
            "open" => self.open_src(target, mini.src),
            "close" => self.close_mini(),
            cmd @ ("toggle" | "prev" | "next" | "seek" | "like") => self.command(mini.src, cmd, msg.value),
            _ => {}
        }
    }

    fn handle(&mut self, target: &Target, ev: Ev) {
        match ev {
            Ev::Mouse => self.mouse(),
            Ev::Tick => {
                self.awake.iter().for_each(|&i| self.poll(i));
                self.yt.tick();
                self.ask_to_pin();
                // A new user picks the services first.
                if self.onboarding_view.is_none() && self.sh.settings.borrow().updates && self.checks.due(SystemTime::now()) {
                    let proxy = self.sh.proxy.clone();
                    std::thread::spawn(move || run_update(&proxy, false));
                }
            }
            Ev::Dock(id) if id == "move" => self.moving = true,
            Ev::Dock(id) if id.starts_with("order:") => self.reorder(&id["order:".len()..]),
            Ev::Dock(id) if id == "fullscreen" => self.toggle_fullscreen(),
            Ev::Dock(id) => match id.strip_prefix("settings") {
                Some(tab) => {
                    self.open_settings(target, tab.strip_prefix(':'));
                    self.window.set_minimized(false);
                    self.window.set_focus();
                }
                None => {
                    if let Some(i) = model::index(&id) {
                        self.go(target, Page::Service(i));
                    }
                }
            },
            Ev::DockSettled => self.place_dock(),
            Ev::Page(src, body) => {
                // A message that was under way when its page was closed.
                if self.view(src).is_none() {
                    return;
                }
                dev_log(&self.sh.dir, &format!("{src:?}: {body}"));
                let Ok(msg) = serde_json::from_str::<PageMsg>(&body) else { return };
                if let Some(m) = msg.media {
                    // A page in the small window loaded anew: it has to show the video alone again.
                    if m == Media::default() && self.pip.as_ref().is_some_and(|p| p.src == src) {
                        self.command(src, "pip", true);
                    }
                    self.report(src, m);
                }
                // A key press can only come from the page on screen; any other page that sends
                // one is not the user.
                let key = msg.key.filter(|_| self.on_screen(src));
                if let Some(cmd) = msg.pip {
                    self.pip_cmd(target, src, &cmd);
                }
                if let Some(n) = msg.drawn {
                    self.yt.drawn(n);
                }
                match src {
                    Src::Tab(id) => self.yt.page(target, id, key, msg.nav, msg.frame),
                    Src::Service(_) => {
                        let place = key.and_then(|k| k.parse::<usize>().ok()?.checked_sub(1));
                        let service = place.and_then(|n| self.sh.settings.borrow().dock().get(n).copied());
                        if let Some(i) = service {
                            self.go(target, Page::Service(i));
                        }
                    }
                }
            }
            Ev::Settings(body) => {
                if let Ok(cmd) = serde_json::from_str(&body) {
                    self.settings_cmd(target, cmd);
                }
            }
            // A second click may arrive after the page has gone.
            Ev::Onboarding(body) if self.page == Some(Page::Onboarding) => {
                match serde_json::from_str(&body) {
                    Ok(OnboardingCmd::Done { services }) => {
                        let mut settings = self.sh.settings.borrow().clone();
                        settings.pick(&services);
                        self.change_settings(settings);
                        let first = self.last_page();
                        self.go(target, first);
                        self.ask_to_pin();
                    }
                    Ok(OnboardingCmd::Painted) => {
                        if let Some(from) = &self.from {
                            from.painted(&self.sh);
                        }
                    }
                    Err(_) => {}
                }
            }
            Ev::Onboarding(_) => {}
            Ev::SettingsChanged => self.render_settings(None),
            Ev::UpdateStatus(msg) => {
                if let Some(wv) = &self.settings_view {
                    let _ = wv.evaluate_script(&format!("showUpdate({})", serde_json::json!(msg)));
                }
            }
            Ev::Quit => self.quit = true,
            Ev::UpdateFound(offer, asked) => {
                let known = self.available.replace(offer).map(|o| o.version);
                let _ = self.dock.evaluate_script("setUpdate(true)");
                self.render_settings(None);
                // Without its text the card is not kept as seen, so `known` keeps it from coming back.
                let other = known != self.available.as_ref().map(|o| o.version.clone());
                if other && self.news.as_ref().is_some_and(|n| n.offer.is_some()) {
                    self.news = None; // an even newer version
                }
                if (asked && self.news.is_none() && self.update.is_none()) || (other && self.offer_is_new()) {
                    self.open_offer(target);
                }
            }
            Ev::UpdateUnknown => self.checks.failed(),
            Ev::UpdateDialog(cmd) => match cmd.as_str() {
                "later" => self.update = None,
                "drag" => {
                    if let Some(d) = &self.update {
                        let _ = d.window.drag_window();
                    }
                }
                "update" => {
                    if let Some(d) = &self.update {
                        let (v, p, cancel) = (d.version.clone(), self.sh.proxy.clone(), d.cancel.clone());
                        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                        std::thread::spawn(move || {
                            let shown = |percent| drop(p.send_event(Ev::UpdateProgress(percent)));
                            let staged = update::download(&v, shown, &cancel);
                            // A cancel that came too late for the download still stops the restart.
                            let staged = staged.and_then(|s| if cancel.load(std::sync::atomic::Ordering::Relaxed) { Err("Cancelled".into()) } else { Ok(s) });
                            let _ = p.send_event(match staged {
                                Ok(staged) => Ev::UpdateStaged(staged),
                                Err(e) => Ev::UpdateFailed(e),
                            });
                        });
                    }
                }
                "cancel" => {
                    if let Some(d) = self.update.take() {
                        d.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                _ => {}
            },
            Ev::UpdateProgress(percent) => {
                if let Some(d) = &self.update {
                    d.progress(percent);
                }
            }
            Ev::UpdateStaged(staged) => {
                // Closing the window meanwhile stops the update as well.
                if let Some(d) = &self.update {
                    d.installing();
                    let (at, p) = (d.window.outer_position().map(|p| [p.x, p.y]).unwrap_or_default(), self.sh.proxy.clone());
                    std::thread::spawn(move || {
                        let _ = p.send_event(match staged.hand_over(at) {
                            Ok(()) => Ev::Quit,
                            Err(e) => Ev::UpdateFailed(e),
                        });
                    });
                }
            }
            Ev::UpdateFailed(e) => {
                note(&self.sh.dir, &format!("update: {e}"));
                if let Some(d) = &self.update {
                    d.failed(update::advice(&e));
                }
            }
            Ev::Arrive => {
                self.window.set_focus();
                if let Some(wv) = self.onboarding_view.as_ref().filter(|_| self.from.take().is_some()) {
                    let _ = wv.evaluate_script("arrive()");
                    let _ = wv.focus();
                }
                if let Some(v) = &self.veil {
                    v.arrive();
                }
            }
            Ev::Veil(msg) => match msg.as_str() {
                "painted" => {
                    if let Some(from) = self.from.take() {
                        from.painted(&self.sh);
                    }
                }
                "done" => {
                    self.veil = None;
                    self.place_news();
                    self.ask_to_pin();
                }
                _ => {}
            },
            Ev::Mini(body) => {
                if let Ok(msg) = serde_json::from_str(&body) {
                    self.mini_cmd(target, msg);
                }
            }
            Ev::News(msg) => {
                if msg == "close" {
                    let after_update = self.news.as_ref().is_some_and(|n| n.offer.is_none());
                    self.close_news();
                    // An offer that had to wait for this card.
                    if after_update && self.offer_is_new() {
                        self.open_offer(target);
                    }
                } else if msg == "update" {
                    self.install(target);
                } else if let Some(n) = &mut self.news {
                    n.height = msg.strip_prefix("height:").and_then(|h| h.parse().ok());
                    self.place_news();
                }
            }
            Ev::Open(i, url) => {
                if let Some(wv) = &self.views[i] {
                    let _ = wv.load_url(&url);
                }
            }
            Ev::Playing(i, playing) => {
                let playing = playing || self.media.get(&Src::Service(i)).is_some_and(|m| m.playing);
                if !playing && !self.shows(Src::Service(i)) && self.awake.remove(&i) {
                    if let Some(wv) = &self.views[i] {
                        suspend(wv, &self.sh.dir, SERVICES[i].id.into());
                        self.slept.insert(i);
                    }
                }
            }
            Ev::Fullscreen(Src::Service(i), on) => {
                if on {
                    self.page_fullscreen.insert(i);
                } else {
                    self.page_fullscreen.remove(&i);
                }
                self.apply_fullscreen();
            }
            Ev::Fullscreen(Src::Tab(id), on) => self.yt.fullscreen(id, on),
            Ev::ApplyFullscreen => self.apply_fullscreen(),
            Ev::F11(src) if self.service_of(src).is_some() => {
                self.fullscreen = !self.fullscreen;
                self.apply_fullscreen();
            }
            Ev::F11(Src::Tab(id)) => self.yt.toggle_fullscreen(id),
            Ev::F11(_) => {}
            Ev::Yt(ev) => self.yt.handle(target, ev),
            Ev::Gone(id) => self.forget(Src::Tab(id)),
            Ev::Focus => {
                self.window.set_minimized(false);
                self.window.set_focus();
            }
        }
    }

    /// Gives the keyboard to what is on screen.
    fn focus_page(&self) {
        let view = match self.page {
            Some(Page::Service(i)) if i == model::youtube() => self.yt.shown().and_then(|id| self.yt.view(id)),
            Some(Page::Service(i)) => self.views[i].as_ref(),
            Some(Page::Settings) => self.settings_view.as_ref(),
            Some(Page::Onboarding) => self.onboarding_view.as_ref(),
            None => None,
        };
        if let Some(wv) = view {
            let _ = wv.focus();
        }
    }
}

/// Lets clicks pass through a window. Not tao's `set_ignore_cursor_events`: the layered style it
/// sets hides a window that never got an opacity.
fn click_through(w: &Window, on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_TRANSPARENT};
    let hwnd = HWND(w.hwnd() as _);
    let flags = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let want = if on { style | flags } else { style & !flags };
        if want != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            if on {
                let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
            }
        }
    }
}

fn open_external(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let _ = std::process::Command::new(format!(r"{windir}\System32\rundll32.exe")).args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}

/// A panic shows a message box and writes crash.log; the app has no console to print to.
fn crash_dialog(dir: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        let _ = std::fs::write(dir.join("crash.log"), info.to_string());
        let text = format!(
            "Screenhall stopped because of an error:\n\n{info}\n\nIf this happens at start, the Microsoft Edge WebView2 runtime may be missing:\nhttps://developer.microsoft.com/microsoft-edge/webview2/\n\nDetails: {}",
            dir.join("crash.log").display()
        );
        unsafe { MessageBoxW(None, &windows::core::HSTRING::from(text), windows::core::w!("Screenhall"), MB_ICONERROR) };
    }));
}

/// With SCREENHALL_LOG set, every message of the pages goes to debug.log in the data folder.
fn dev_log(dir: &Path, line: &str) {
    use std::io::Write;
    if std::env::var_os("SCREENHALL_LOG").is_none() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("debug.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Asks GitHub for a newer Screenhall. `asked`: the user wants to know now, so the settings page gets
/// an answer in any case.
fn run_update(proxy: &EventLoopProxy<Ev>, asked: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        if asked {
            let _ = proxy.send_event(Ev::UpdateStatus("Already checking for updates.".into()));
        }
        return;
    }
    let status = match update::check() {
        Ok(Some(offer)) => {
            let _ = proxy.send_event(Ev::UpdateFound(offer, asked));
            String::new()
        }
        Ok(None) => format!("Screenhall {} is up to date.", update::CURRENT),
        Err(e) => {
            let _ = proxy.send_event(Ev::UpdateUnknown);
            e
        }
    };
    if asked {
        let _ = proxy.send_event(Ev::UpdateStatus(status));
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// Sends an event again and again until the app is gone.
fn every(pause: Duration, proxy: EventLoopProxy<Ev>, ev: fn() -> Ev) {
    std::thread::spawn(move || {
        while proxy.send_event(ev()).is_ok() {
            std::thread::sleep(pause);
        }
    });
}

/// "Restart now" starts the new process while the old one is still quitting.
fn wait_for_old() {
    let Some(pid) = std::env::var(WAIT_PID).ok().and_then(|p| p.parse::<u32>().ok()) else { return };
    wait_for(pid, Duration::from_secs(10));
    // Child processes inherit the environment; they must not wait again.
    unsafe { std::env::remove_var(WAIT_PID) };
}

/// Waits until a process has ended.
fn wait_for(pid: u32, time: Duration) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, time.as_millis() as u32);
            let _ = CloseHandle(h);
        }
    }
}

/// wry's own arguments, which are lost as soon as any are given, plus Screenhall's.
fn browser_args(gpu: bool) -> String {
    let mut args = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required".to_string();
    if !gpu {
        args.push_str(" --disable-gpu");
    }
    // For tests: lets a debugger on this machine look into the pages, without any sound.
    if let Some(port) = std::env::var("SCREENHALL_DEBUG_PORT").ok().and_then(|p| p.parse::<u16>().ok()) {
        args.push_str(&format!(" --remote-debugging-port={port} --mute-audio"));
    }
    args
}

fn main() {
    setup::main();
    shortcut::introduce();
    wait_for_old();
    update::after_update();
    let dir = model::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    crash_dialog(dir.clone());
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let p = proxy.clone();
    if !instance::claim(&dir, move || {
        let _ = p.send_event(Ev::Focus);
    }) {
        return;
    }

    let from = arrive::Arrive::take();
    if from.as_ref().is_some_and(|f| f.pin) {
        pin::wish(&dir);
    }
    let news = news::pending(&dir);
    if let Some(on) = from.as_ref().and_then(|f| f.updates) {
        if let Err(e) = model::choose_updates(&dir, on) {
            note(&dir, &format!("choice of the installer: {e}"));
        }
    }
    let settings = model::load_settings(&dir);
    let shared = Rc::new(Shared {
        ctx: RefCell::new(WebContext::new(Some(dir.join("webview")))),
        args: browser_args(settings.gpu),
        proxy: proxy.clone(),
        dir,
        settings: RefCell::new(settings),
    });
    let mut app = App::new(&event_loop, shared, from);
    let first = model::first_start(&app.sh.dir, &app.session);
    if !first {
        app.open_veil(&event_loop);
    }
    match app.last_page() {
        _ if first => app.open_onboarding(),
        Page::Settings => app.open_settings(&event_loop, None),
        page => app.go(&event_loop, page),
    }
    if let Some(update) = news.filter(|_| !first) {
        app.news = Some(news::News::new(&event_loop, &app.window, &app.sh, &update));
    }
    every(Duration::from_millis(50), proxy.clone(), || Ev::Mouse);
    every(Duration::from_secs(5), proxy, || Ev::Tick);

    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(ev) => app.handle(target, ev),
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_), .. } => app.layout(window_id),
            // Windows gives the keyboard to the frame, at the start as well as after Alt+Tab.
            Event::WindowEvent { window_id, event: WindowEvent::Focused(true), .. } if window_id == app.window.id() => app.focus_page(),
            Event::WindowEvent { window_id, event: WindowEvent::Moved(_), .. } if window_id == app.window.id() => app.moved(),
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if window_id == app.window.id() {
                    app.quit = true;
                } else if app.update.as_ref().is_some_and(|d| d.window.id() == window_id) {
                    app.update = None;
                } else if app.news.as_ref().is_some_and(|n| n.window.id() == window_id) {
                    app.news = None;
                } else if app.pip.as_ref().is_some_and(|p| p.window.id() == window_id) {
                    if let Some(src) = app.pip.as_ref().map(|p| p.src) {
                        app.command(src, "pause", ());
                    }
                    app.close_pip();
                } else if app.mini.as_ref().is_some_and(|m| m.window.id() == window_id) {
                    app.close_mini();
                } else {
                    app.yt.close_window(window_id);
                }
            }
            _ => {}
        }
        if app.quit {
            app.remember_window();
            app.remember_small();
            app.yt.quit();
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads() {
        for (input, want) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(super::base64(input.as_bytes()), want);
        }
    }

    #[test]
    fn only_spotify_reconnects_after_sleep() {
        let ids: Vec<_> = super::SERVICES.iter().map(|s| s.id).filter(|id| super::after_sleep(id).is_some()).collect();
        assert_eq!(ids, ["spotify"]);
    }

    #[test]
    fn onboarding_answers_parse() {
        for (body, want) in [(r#"{"cmd":"done","services":["spotify"]}"#, &["spotify"][..]), (r#"{"cmd":"done","services":[]}"#, &[])] {
            let Ok(super::OnboardingCmd::Done { services }) = serde_json::from_str(body) else { panic!("{body}") };
            assert_eq!(services, want);
        }
        assert!(matches!(serde_json::from_str(r#"{"cmd":"painted"}"#), Ok(super::OnboardingCmd::Painted)));
    }

    #[test]
    fn placeholders_are_filled() {
        assert!(super::media_script(0).contains(r#""id":"netflix""#));
        assert!(super::DOCK_HTML.contains("/*SERVICES*/ []"));
        assert!(super::ONBOARDING_HTML.contains("/*SERVICES*/ []") && super::ONBOARDING_HTML.contains("/*FROM*/ null"));
        assert!(crate::arrive::VEIL_HTML.contains("/*FROM*/ {}") && crate::setup::SETUP_HTML.contains("/*INFO*/ {}"));
        for html in [super::DOCK_HTML, super::SETTINGS_HTML, super::ONBOARDING_HTML, crate::float::MINI_HTML, crate::news::NEWS_HTML, crate::setup::SETUP_HTML, crate::arrive::VEIL_HTML, crate::youtube::BAR_HTML] {
            assert!(super::themed(html).contains("--accent: #6b9ce0"), "a page without the THEME marker");
            assert!(!["SCENE", "LOGO"].iter().any(|m| super::themed(html).contains(&format!("<!--{m}-->"))), "a marker nobody fills");
        }
    }
}
