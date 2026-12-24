//! YouTube the way the tube app has it: tabs in Screenhall's window (the host), tabs dragged out into
//! windows of their own, one WebView2 per tab. Hidden tabs are never suspended: pages woken from
//! TrySuspend kept hanging (events.log, 0.1.9). Restored and middle-clicked tabs are only created
//! when first shown.

use crate::still::Still;
use crate::yt_model::{self as model, Closed, HOME, Session, Tab, Tabs, WinSession};
use crate::{BG, Ev, Shared, Src, Target, logical_size, on_screen, open_external};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::{Fullscreen, Theme, Window, WindowBuilder, WindowId},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE, COREWEBVIEW2_PROCESS_KIND, COREWEBVIEW2_PROCESS_KIND_RENDERER,
    ICoreWebView2_8, ICoreWebView2_20, ICoreWebView2Environment13, ICoreWebView2FrameInfo2, ICoreWebView2ProcessExtendedInfoCollection,
};
use webview2_com::{
    GetProcessExtendedInfosCompletedHandler, IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler, ProcessFailedEventHandler,
};
use windows::core::{BOOL, Interface};
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

pub(crate) const BAR_HTML: &str = include_str!("yt_bar.html");
const PAGE_JS: &str = include_str!("yt_page.js");
const TIP_OUT_JS: &str = include_str!("tip_out.js");
const DRAWN_JS: &str = include_str!("drawn.js");
// YouTube pages hold more than one <video> (the hover preview player too), so "playing" looks at
// all of them and the position comes from the main player (#movie_player).
const STATE_JS: &str = "(() => { const vs = [...document.querySelectorAll('video')]; \
    const main = document.querySelector('#movie_player video'); \
    return { t: main ? main.currentTime : 0, playing: vs.some(v => !v.paused && !v.ended), href: location.href }; })()";
/// Windows closed within this many seconds of each other count as one "close all windows".
const BURST_GAP: f64 = 2.0;

#[derive(Debug)]
pub enum YtEv {
    Rebuild(u64),
    Bar(WindowId, String),
    Title(u64, String),
    /// A title from YouTube's oEmbed, for a tab whose page is not created yet.
    Named(u64, String),
    Open(u64, String),
    State(u64, String),
    /// A tab started or stopped making sound, or was (un)muted.
    Audio(u64),
    /// A tab dropped on another window's tab bar, at the index that bar computed.
    Drop { tab: u64, to: WindowId, at: String },
    /// Time is up for the watchdog's check with this number.
    Checked(u64, u64),
    /// Time is up for the still with this number.
    Uncover(u64),
    /// WebView2 reports the tab's page process as crashed or hanging.
    Failed(u64, COREWEBVIEW2_PROCESS_FAILED_KIND),
}

/// How long a shown tab gets to draw a frame before the watchdog acts.
const DRAW_WITHIN: std::time::Duration = std::time::Duration::from_millis(2500);

/// How long a still may cover a window whose pages do not report their new picture.
const COVER_AT_MOST: std::time::Duration = std::time::Duration::from_millis(400);

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum BarCmd {
    Activate { i: usize },
    Close { i: usize },
    Mute { i: usize },
    Rebuild { i: usize },
    /// Collapses or expands the tab list on the left.
    Collapse,
    /// The tab list's right edge is dragged; `done` once the mouse is released.
    Width { width: f64, done: bool },
    Move { from: usize, to: usize },
    Detach { i: usize, x: f64, y: f64 },
    New,
    /// Opens a closed tab or window again.
    Reopen { i: usize },
    Paste,
    /// Shows a tab's name over the page beside the tab list, or hides it.
    Tip { tip: Option<Tip> },
    /// The mouse left the tab list while a name with a close button shows.
    Leave,
    Settings,
    Back,
    Forward,
    Reload,
    Key { key: String },
    /// The tab list drew in its new width (drawn.js).
    Drawn { n: u64 },
}

/// See tip_out.js.
#[derive(Deserialize)]
struct Tip {
    text: String,
    y: f64,
    dpr: f64,
    /// With a button that closes this tab.
    close: Option<u64>,
}

#[derive(Deserialize)]
struct State {
    t: f64,
    href: String,
}

struct Win {
    window: Rc<Window>,
    bar: WebView,
    tabs: Tabs,
    /// The tab whose WebView is currently visible in this window.
    shown: Option<u64>,
    /// The page asked for fullscreen.
    fullscreen: bool,
    /// Place and size before the window was minimized, which reports garbage meanwhile.
    last: std::cell::Cell<Option<[f64; 4]>>,
}

/// Covers a window while its tab list and page change width.
struct Cover {
    _still: Still,
    n: u64,
    /// Who still has to draw: the tab list and the page.
    waiting: u8,
}

pub struct Yt {
    sh: Rc<Shared>,
    main: Rc<Window>,
    host: WindowId,
    /// YouTube is the service on screen.
    visible: bool,
    /// Last session's windows until YouTube is opened for the first time.
    saved: Option<(WinSession, Vec<WinSession>)>,
    wins: HashMap<WindowId, Win>,
    /// Order of the windows besides the host, for the session file.
    order: Vec<WindowId>,
    /// Closed tabs and windows, newest first.
    closed: Vec<Closed>,
    live: HashMap<u64, WebView>,
    /// Hidden running tabs, polled for their position.
    awake: HashMap<u64, Instant>,
    /// The tab a small window shows or controls.
    pub held: Option<u64>,
    /// The tab whose WebView is in the picture-in-picture window.
    pub floating: Option<u64>,
    /// Watchdog: shown tabs asked to draw a frame, with the check's number and whether the next
    /// miss builds the page anew (the first one only hides and shows it again).
    checks: HashMap<u64, (u64, bool)>,
    next_check: u64,
    covers: HashMap<WindowId, Cover>,
    next_cover: u64,
    /// The tab whose page shows a tooltip of the tab list, and the tab its close button closes.
    tipped: Option<(u64, Option<u64>)>,
}

/// `sidebar`: width of the tab list on the left (Settings::sidebar).
/// The tab list's width and whether it is at the right.
type Side = (f64, bool);

fn content_rect(w: &Win, (sidebar, right): Side) -> Rect {
    let size = logical_size(&w.window);
    let bar = if w.fullscreen { 0.0 } else { sidebar };
    Rect {
        position: LogicalPosition::new(if right { 0.0 } else { bar }, 0.0).into(),
        size: LogicalSize::new((size.width - bar).max(0.0), size.height).into(),
    }
}

fn bar_rect(w: &Win, (sidebar, right): Side) -> Rect {
    let size = logical_size(&w.window);
    let width = if w.fullscreen { 0.0 } else { sidebar };
    let x = if right { (size.width - width).max(0.0) } else { 0.0 };
    Rect { position: LogicalPosition::new(x, 0.0).into(), size: LogicalSize::new(width, size.height).into() }
}

/// (makes sound, is muted). Sound counts as playing while muted, too.
fn audio(wv: &WebView) -> (bool, bool) {
    let Ok(core) = wv.webview().cast::<ICoreWebView2_8>() else { return (false, false) };
    let (mut playing, mut muted) = (BOOL::default(), BOOL::default());
    unsafe {
        let _ = core.IsDocumentPlayingAudio(&mut playing);
        let _ = core.IsMuted(&mut muted);
    }
    (playing.as_bool(), muted.as_bool())
}

/// Top-left of the window's client area in logical screen coordinates.
fn client_origin(w: &Window) -> Option<LogicalPosition<f64>> {
    Some(w.inner_position().ok()?.to_logical(w.scale_factor()))
}

impl Yt {
    pub fn new(sh: Rc<Shared>, main: Rc<Window>) -> Yt {
        let s: Session = crate::model::load_json(&sh.dir.join("youtube.json"));
        Yt {
            host: main.id(),
            sh,
            main,
            visible: false,
            saved: Some((s.host, s.windows)),
            wins: HashMap::new(),
            order: Vec::new(),
            closed: s.closed,
            live: HashMap::new(),
            awake: HashMap::new(),
            held: None,
            floating: None,
            checks: HashMap::new(),
            next_check: 0,
            covers: HashMap::new(),
            next_cover: 0,
            tipped: None,
        }
    }

    fn side(&self) -> Side {
        let s = &self.sh.settings.borrow().youtube;
        (s.sidebar(), s.right)
    }

    /// Puts YouTube into Screenhall's window; the first time this also opens last session's windows.
    pub fn show(&mut self, target: &Target) {
        self.visible = true;
        if let Some((host, windows)) = self.saved.take() {
            self.add_window(self.main.clone(), Tabs::from_saved(&host), None);
            for s in windows.iter().filter(|s| !s.tabs.is_empty()) {
                self.new_window(target, Tabs::from_saved(s), s.bounds, None);
            }
        } else {
            let _ = self.wins[&self.host].bar.set_visible(true);
        }
        self.layout(self.host);
        self.activate(self.host, self.wins[&self.host].tabs.active);
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.hide_tip();
        let Some(w) = self.wins.get_mut(&self.host) else { return };
        let _ = w.bar.set_visible(false);
        if let Some(id) = w.shown.take().filter(|&id| self.floating != Some(id)) {
            self.leave(id);
        }
    }

    /// The tab on screen in Screenhall's window.
    pub fn shown(&self) -> Option<u64> {
        self.wins.get(&self.host)?.shown
    }

    pub fn is_shown(&self, id: u64) -> bool {
        self.wins.values().any(|w| w.shown == Some(id))
    }

    /// Whether the tab belongs to Screenhall's window and not to one of its own.
    pub fn in_host(&self, id: u64) -> bool {
        self.wins.get(&self.host).is_some_and(|w| w.tabs.index_of(id).is_some())
    }

    pub fn view(&self, id: u64) -> Option<&WebView> {
        self.live.get(&id)
    }

    pub fn host_fullscreen(&self) -> bool {
        self.wins.get(&self.host).is_some_and(|w| w.fullscreen)
    }

    /// The dock's fullscreen button while YouTube is on screen: like F11 on its tab.
    pub fn toggle_host_fullscreen(&mut self) {
        let on = self.host_fullscreen();
        if on {
            self.script(self.host, "document.fullscreenElement && document.exitFullscreen()");
        }
        self.set_fullscreen(self.host, !on);
    }

    /// Selects a tab of Screenhall's window, for when YouTube is shown next.
    pub fn select(&mut self, id: u64) {
        if let Some(w) = self.wins.get_mut(&self.host) {
            if let Some(i) = w.tabs.index_of(id) {
                w.tabs.activate(i);
            }
        }
    }

    /// The picture-in-picture tab comes back into Screenhall's window, hidden.
    pub fn land(&mut self) {
        let Some(id) = self.floating.take() else { return };
        if let Some(wv) = self.live.get(&id) {
            let _ = wv.set_visible(false);
            let _ = wv.reparent(self.main.hwnd());
            self.awake.insert(id, Instant::now());
        }
    }

    /// Frees the memory of Screenhall's tabs; they load again when YouTube is opened.
    pub fn unload(&mut self) {
        let ids: Vec<u64> = self.wins.get(&self.host).map_or(Vec::new(), |w| w.tabs.list.iter().map(|t| t.id).collect());
        ids.into_iter().for_each(|id| self.drop_tab(id));
    }

    /// Which window holds tab `id`, and at which index.
    fn find(&self, id: u64) -> Option<(WindowId, usize)> {
        self.wins.iter().find_map(|(wid, w)| w.tabs.index_of(id).map(|i| (*wid, i)))
    }

    /// Opens a window and shows its active tab. `moving`: a live tab coming from another window,
    /// whose WebView is moved in before it is shown, so it neither reloads nor stops playing.
    fn new_window(&mut self, target: &Target, tabs: Tabs, bounds: Option<[f64; 4]>, moving: Option<u64>) -> WindowId {
        let mut wb = WindowBuilder::new()
            .with_title("YouTube - Screenhall")
            .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
            .with_theme(Some(Theme::Dark))
            .with_background_color(BG)
            .with_min_inner_size(LogicalSize::new(480.0, 320.0));
        wb = match bounds {
            Some([x, y, w, h]) if on_screen(target, x, y) => wb.with_position(LogicalPosition::new(x, y)).with_inner_size(LogicalSize::new(w, h)),
            Some([_, _, w, h]) => wb.with_inner_size(LogicalSize::new(w, h)),
            None => wb.with_inner_size(LogicalSize::new(1280.0, 800.0)),
        };
        let window = Rc::new(wb.build(target).expect("create window"));
        let wid = window.id();
        self.order.push(wid);
        self.add_window(window, tabs, moving);
        let active = self.wins[&wid].tabs.active;
        self.activate(wid, active);
        wid
    }

    fn add_window(&mut self, window: Rc<Window>, tabs: Tabs, moving: Option<u64>) {
        if let Some(wv) = moving.and_then(|id| self.live.get(&id)) {
            let _ = wv.reparent(window.hwnd());
        }
        let wid = window.id();
        let p = self.sh.proxy.clone();
        let bar = WebViewBuilder::new_with_web_context(&mut self.sh.ctx.borrow_mut())
            .with_additional_browser_args(&self.sh.args)
            .with_html(crate::themed(BAR_HTML).replace("/*LOGO*/", &crate::icons::url(crate::model::youtube())))
            .with_background_color(BG)
            .with_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(self.side().0, logical_size(&window).height).into(),
            })
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Yt(YtEv::Bar(wid, req.body().clone())));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&*window)
            .expect("create tab bar");
        fetch_titles(&self.sh.proxy, tabs.list.iter().filter(|t| t.title.is_empty()).map(|t| (t.id, t.url.clone())).collect());
        self.wins.insert(wid, Win { window, bar, tabs, shown: None, fullscreen: false, last: Default::default() });
        self.layout(wid);
    }

    fn build_tab(&mut self, wid: WindowId, id: u64) {
        let w = &self.wins[&wid];
        let Some(i) = w.tabs.index_of(id) else { return };
        let tab = &w.tabs.list[i];
        let settings = self.sh.settings.borrow();
        let rect = content_rect(w, (settings.youtube.sidebar(), settings.youtube.right));
        let script = format!("window.__yt = {};\n{PAGE_JS}", serde_json::to_string(&settings.youtube).unwrap());
        let service = crate::model::youtube();
        let (p1, p2, p3) = (self.sh.proxy.clone(), self.sh.proxy.clone(), self.sh.proxy.clone());
        let wv = WebViewBuilder::new_with_web_context(&mut self.sh.ctx.borrow_mut())
            .with_additional_browser_args(&self.sh.args)
            .with_url(model::resume_url(&tab.url, tab.time))
            .with_initialization_script_for_main_only(script, true)
            .with_initialization_script_for_main_only(crate::media_script(service), true)
            .with_ipc_handler(move |req| {
                let _ = p1.send_event(Ev::Page(Src::Tab(id), req.body().clone()));
            })
            .with_navigation_handler(|url| {
                if model::allowed(&url) {
                    return true;
                }
                open_external(&url);
                false
            })
            .with_new_window_req_handler(move |url, _| {
                // Ctrl/middle click and target=_blank: a background tab, like in a browser.
                if model::allowed(&url) {
                    let _ = p2.send_event(Ev::Yt(YtEv::Open(id, url)));
                } else {
                    open_external(&url);
                }
                NewWindowResponse::Deny
            })
            .with_bounds(rect)
            .with_background_color(BG)
            .with_visible(false)
            .with_document_title_changed_handler(move |title| {
                let _ = p3.send_event(Ev::Yt(YtEv::Title(id, title)));
            })
            .build_as_child(&*w.window)
            .expect("create tab webview");
        crate::hook(&wv, Src::Tab(id), &self.sh.proxy);
        crate::set_zoom(&wv, settings.of(service).zoom);
        // Missing in WebView2 runtimes before 2022: then there is just no speaker icon.
        if let Ok(core) = wv.webview().cast::<ICoreWebView2_8>() {
            let (p5, p6) = (self.sh.proxy.clone(), self.sh.proxy.clone());
            let playing = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_, _| {
                let _ = p5.send_event(Ev::Yt(YtEv::Audio(id)));
                Ok(())
            }));
            let muted = IsMutedChangedEventHandler::create(Box::new(move |_, _| {
                let _ = p6.send_event(Ev::Yt(YtEv::Audio(id)));
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = core.add_IsDocumentPlayingAudioChanged(&playing, &mut token);
                let _ = core.add_IsMutedChanged(&muted, &mut token);
            }
        }
        let p7 = self.sh.proxy.clone();
        let failed = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                unsafe { args.ProcessFailedKind(&mut kind)? };
            }
            let _ = p7.send_event(Ev::Yt(YtEv::Failed(id, kind)));
            Ok(())
        }));
        let mut token = 0i64;
        let _ = unsafe { wv.webview().add_ProcessFailed(&failed, &mut token) };
        drop(settings);
        self.live.insert(id, wv);
    }

    fn activate(&mut self, wid: WindowId, i: usize) {
        self.hide_tip();
        let visible = self.visible || wid != self.host;
        let Some(w) = self.wins.get_mut(&wid) else { return };
        if i >= w.tabs.list.len() {
            return;
        }
        w.tabs.activate(i);
        if !visible {
            return;
        }
        let id = w.tabs.list[i].id;
        let old = w.shown.replace(id);
        let leave_fullscreen = w.fullscreen && old != Some(id);
        // A tab that just moved to another window is not "left": it keeps running there.
        if let Some(old) = old.filter(|&o| o != id && w.tabs.index_of(o).is_some()) {
            self.leave(old);
        }
        let fresh = !self.live.contains_key(&id);
        if fresh {
            self.build_tab(wid, id);
        }
        self.awake.remove(&id);
        if leave_fullscreen {
            self.set_fullscreen(wid, false);
        }
        let w = &self.wins[&wid];
        let wv = &self.live[&id];
        let _ = wv.set_bounds(content_rect(w, self.side()));
        let _ = wv.set_visible(true);
        crate::wake(wv);
        let _ = wv.focus();
        self.render_bar(wid);
        if !fresh {
            self.check(id, false);
        }
    }

    /// Watchdog for "the picture stands still and clicks do nothing": a shown tab must draw a
    /// frame within DRAW_WITHIN. A first miss hides and shows it again, a second builds its page
    /// anew at the same address. `rebuild`: act on the first miss already.
    fn check(&mut self, id: u64, rebuild: bool) {
        let Some(wv) = self.live.get(&id) else { return };
        self.next_check += 1;
        let n = self.next_check;
        // Showing the tab again while a miss is pending must not start the count over.
        let rebuild = rebuild || self.checks.get(&id).is_some_and(|c| c.1);
        self.checks.insert(id, (n, rebuild));
        // A hanging page never runs this, a frozen one never draws.
        let _ = wv.evaluate_script(&format!("requestAnimationFrame(() => window.ipc.postMessage('{{\"frame\":{n}}}'))"));
        let p = self.sh.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(DRAW_WITHIN);
            let _ = p.send_event(Ev::Yt(YtEv::Checked(id, n)));
        });
    }

    /// Whether the tab is on screen in a window that can draw right now.
    fn drawable(&self, id: u64) -> bool {
        let Some((wid, _)) = self.find(id) else { return false };
        let w = &self.wins[&wid];
        w.shown == Some(id) && (wid != self.host || self.visible) && w.window.is_visible() && !w.window.is_minimized() && self.floating != Some(id)
    }

    fn checked(&mut self, id: u64, n: u64) {
        let Some(&(pending, rebuild)) = self.checks.get(&id) else { return };
        if pending != n {
            return;
        }
        self.checks.remove(&id);
        // Hidden or minimized meanwhile: a page there does not draw, and that is fine.
        if !self.drawable(id) {
            return;
        }
        let url = self.find(id).map(|(wid, i)| self.wins[&wid].tabs.list[i].url.clone()).unwrap_or_default();
        if rebuild {
            crate::note(&self.sh.dir, &format!("tab {id}: still no frame, ending its page process ({url})"));
            self.renew(id);
        } else if let Some(wv) = self.live.get(&id) {
            crate::note(&self.sh.dir, &format!("tab {id}: no frame after showing it, hiding and showing it again ({url})"));
            let _ = wv.set_visible(false);
            let _ = wv.set_visible(true);
            crate::wake(wv);
            let _ = wv.focus();
            self.check(id, true);
        }
    }

    /// The reload. WebView2's own waits for a hanging page, up to 20 s, and a page built anew lands
    /// in the same hanging process while that lives. So the tab's page process is ended: WebView2
    /// reports it exited and YtEv::Failed reloads the tab in a new one.
    fn renew(&mut self, id: u64) {
        // Its page is gone in a moment: a frame that is due now is no sign of a hang.
        self.checks.remove(&id);
        let Some(wv) = self.live.get(&id) else { return };
        let frame = wv.webview().cast::<ICoreWebView2_20>().ok().and_then(|c| {
            let mut f = 0;
            unsafe { c.FrameId(&mut f) }.ok().map(|_| f)
        });
        let env = wv.environment().cast::<ICoreWebView2Environment13>().ok();
        // Runtimes before 2023 have neither: then building it anew is all there is.
        let (Some(frame), Some(env)) = (frame, env) else { return self.rebuild(id) };
        let (p, dir) = (self.sh.proxy.clone(), self.sh.dir.clone());
        let handler = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |_, infos| {
            match infos.and_then(|i| renderer_of(&i, frame)) {
                Some(pid) if end_process(pid) => {}
                _ => {
                    crate::note(&dir, &format!("tab {id}: its page process was not found, building it anew"));
                    let _ = p.send_event(Ev::Yt(YtEv::Rebuild(id)));
                }
            }
            Ok(())
        }));
        if unsafe { env.GetProcessExtendedInfos(&handler) }.is_err() {
            self.rebuild(id);
        }
    }

    /// Throws the tab's page away and builds it again at its address, shown where it was.
    fn rebuild(&mut self, id: u64) {
        let Some((wid, i)) = self.find(id) else { return };
        if self.floating == Some(id) {
            if let Some(wv) = self.live.get(&id) {
                let _ = wv.reload();
            }
            return;
        }
        self.checks.remove(&id);
        let muted = self.live.remove(&id).map(|wv| {
            // The browser process knows the address even while the page hangs; the polled one lags.
            if let Some(url) = wv.url().ok().filter(|u| model::allowed(u)) {
                self.wins.get_mut(&wid).unwrap().tabs.list[i].url = url;
            }
            audio(&wv).1
        });
        self.build_tab(wid, id);
        if muted == Some(true) {
            if let Ok(core) = self.live[&id].webview().cast::<ICoreWebView2_8>() {
                let _ = unsafe { core.SetIsMuted(true) };
            }
        }
        if self.wins[&wid].shown == Some(id) {
            let w = &self.wins[&wid];
            let wv = &self.live[&id];
            let _ = wv.set_bounds(content_rect(w, self.side()));
            let _ = wv.set_visible(true);
            let _ = wv.focus();
        }
        self.render_bar(wid);
    }

    /// Hides a tab. It keeps running.
    fn leave(&mut self, id: u64) {
        let Some(wv) = self.live.get(&id) else { return };
        let _ = wv.set_visible(false);
        self.awake.insert(id, Instant::now());
        self.poll(id);
    }

    fn poll(&self, id: u64) {
        let Some(wv) = self.live.get(&id) else { return };
        let p = self.sh.proxy.clone();
        let _ = wv.evaluate_script_with_callback(STATE_JS, move |r| {
            let _ = p.send_event(Ev::Yt(YtEv::State(id, r)));
        });
    }

    fn drop_tab(&mut self, id: u64) {
        self.live.remove(&id); // dropping the WebView destroys it
        self.awake.remove(&id);
        let _ = self.sh.proxy.send_event(Ev::Gone(id));
    }

    fn close_tab(&mut self, wid: WindowId, i: usize) {
        let Some(w) = self.wins.get_mut(&wid) else { return };
        if w.tabs.list.len() == 1 && i == 0 {
            if wid != self.host {
                self.close_window(wid);
                return;
            }
            // Screenhall's window stays, so YouTube starts over.
            w.tabs.push(HOME);
        }
        let Some(tab) = w.tabs.take(i) else { return };
        if w.shown == Some(tab.id) {
            w.shown = None;
        }
        let (unshown, next) = (w.shown.is_none(), w.tabs.active);
        self.drop_tab(tab.id);
        if let Some(c) = Closed::tab(tab, i) {
            model::remember(&mut self.closed, c);
        }
        if unshown {
            self.activate(wid, next);
        }
        self.closed_changed();
    }

    /// Saves the closed tabs and windows and shows them in every tab list and the settings.
    fn closed_changed(&self) {
        self.save();
        self.wins.keys().for_each(|&wid| self.render_bar(wid));
        let _ = self.sh.proxy.send_event(Ev::SettingsChanged);
    }

    /// Closes a window besides the host with its tabs, like a browser, and remembers it for "reopen".
    pub fn close_window(&mut self, wid: WindowId) {
        let Some(w) = self.wins.get(&wid).filter(|_| wid != self.host) else { return };
        let saved = w.tabs.to_saved(window_bounds(w));
        self.remove_window(wid);
        model::remember(&mut self.closed, Closed::window(saved));
        self.closed_changed();
    }

    /// Drops a window and its tabs without remembering it.
    fn remove_window(&mut self, wid: WindowId) {
        if let Some(w) = self.wins.remove(&wid) {
            for t in &w.tabs.list {
                self.drop_tab(t.id);
            }
        }
        self.order.retain(|&o| o != wid);
    }

    /// Needs the windows of the last session to be open already (`show`).
    pub fn reopen(&mut self, target: &Target, i: usize) {
        self.reopen_in(target, self.host, i);
    }

    /// A closed window opens as one again, a closed tab at its old place in window `wid`.
    fn reopen_in(&mut self, target: &Target, wid: WindowId, i: usize) {
        if i >= self.closed.len() {
            return;
        }
        let c = self.closed.remove(i);
        let mut tabs = Tabs::from_saved(&c.saved);
        if let Some(at) = c.tab_at {
            let Some(tab) = tabs.take(0) else { return };
            let Some(w) = self.wins.get_mut(&wid) else { return };
            let at = w.tabs.insert(tab, at);
            self.activate(wid, at);
        } else {
            let wid = self.new_window(target, tabs, c.saved.bounds, None);
            self.wins[&wid].window.set_focus();
        }
        self.closed_changed();
    }

    /// The closed windows for the settings page: place in the closed list and tab titles.
    pub fn closed_windows(&self) -> Vec<(usize, Vec<&str>)> {
        self.closed.iter().enumerate().filter(|(_, c)| c.tab_at.is_none()).map(|(i, c)| (i, c.saved.tabs.iter().map(name).collect())).collect()
    }

    /// A tab dragged out of the bar: onto another window's bar it joins that window,
    /// anywhere else it becomes a window of its own.
    fn detach(&mut self, target: &Target, wid: WindowId, i: usize, x: f64, y: f64) {
        let Some(id) = self.wins.get(&wid).and_then(|w| w.tabs.list.get(i)).map(|t| t.id) else { return };
        let (sidebar, right) = self.side();
        let over = self.wins.iter().find(|(other, w)| {
            **other != wid
                && (self.visible || **other != self.host)
                && client_origin(&w.window).is_some_and(|o| {
                    let size = logical_size(&w.window);
                    let left = if right { o.x + size.width - sidebar } else { o.x };
                    x >= left - 8.0 && x <= left + sidebar + 8.0 && y >= o.y - 8.0 && y <= o.y + size.height + 8.0
                })
        });
        if let Some((&to, w)) = over {
            // Ask that bar where between its tabs the drop landed; the answer comes back as YtEv::Drop.
            let local = client_origin(&w.window).map_or(0.0, |o| y - o.y);
            let p = self.sh.proxy.clone();
            let _ = w.bar.evaluate_script_with_callback(&format!("insertIndex({local})"), move |at| {
                let _ = p.send_event(Ev::Yt(YtEv::Drop { tab: id, to, at }));
            });
            return;
        }
        let w = self.wins.get_mut(&wid).unwrap();
        if w.tabs.list.len() < 2 {
            return;
        }
        let tab = w.tabs.take(i).unwrap();
        let was_shown = w.shown == Some(id);
        if was_shown {
            w.shown = None;
        }
        let size = logical_size(&w.window);
        // The new window appears under the cursor, grabbed roughly where the tab was held.
        let bounds = [x - 120.0, y - 20.0, size.width, size.height];
        let nid = self.new_window(target, Tabs::with_tab(tab), Some(bounds), Some(id));
        self.wins[&nid].window.set_focus();
        self.after_tab_left(wid, was_shown);
    }

    /// The source window after one of its tabs moved away: show the next tab, or close it if empty.
    fn after_tab_left(&mut self, wid: WindowId, was_shown: bool) {
        let w = self.wins.get_mut(&wid).unwrap();
        if w.tabs.list.is_empty() && wid == self.host {
            w.tabs.push(HOME);
        }
        if w.tabs.list.is_empty() {
            self.remove_window(wid);
        } else if was_shown {
            let next = w.tabs.active;
            self.activate(wid, next);
        } else {
            self.render_bar(wid);
        }
        self.save();
    }

    fn drop_on(&mut self, tab_id: u64, to: WindowId, at: usize) {
        let Some((from, i)) = self.find(tab_id) else { return };
        if from == to || !self.wins.contains_key(&to) || (to == self.host && !self.visible) {
            return;
        }
        let w = self.wins.get_mut(&from).unwrap();
        let tab = w.tabs.take(i).unwrap();
        let was_shown = w.shown == Some(tab_id);
        if was_shown {
            w.shown = None;
        }
        if let Some(wv) = self.live.get(&tab_id) {
            let _ = wv.reparent(self.wins[&to].window.hwnd());
        }
        let i = self.wins.get_mut(&to).unwrap().tabs.insert(tab, at);
        self.activate(to, i);
        self.wins[&to].window.set_focus();
        self.after_tab_left(from, was_shown);
    }

    fn render_bar(&self, wid: WindowId) {
        let w = &self.wins[&wid];
        let tabs: Vec<_> = w
            .tabs
            .list
            .iter()
            .map(|t| {
                let (sound, muted) = self.live.get(&t.id).map_or((false, false), audio);
                serde_json::json!({ "id": t.id, "title": name(t), "url": t.url, "sound": sound, "muted": muted })
            })
            .collect();
        // A closed window shows the tab that was selected in it.
        let closed: Vec<_> = self
            .closed
            .iter()
            .map(|c| {
                let tab = c.saved.tabs.get(c.saved.active).or(c.saved.tabs.first());
                serde_json::json!({ "title": tab.map(name), "url": tab.map(|t| &t.url), "tabs": c.saved.tabs.len(), "window": c.tab_at.is_none() })
            })
            .collect();
        let settings = &self.sh.settings.borrow().youtube;
        let shown = w.tabs.list.get(w.tabs.active).and_then(|t| self.live.get(&t.id));
        let (back, forward) = shown.map_or((false, false), crate::history);
        let data = serde_json::json!({ "tabs": tabs, "closed": closed, "active": w.tabs.active, "collapsed": settings.collapsed, "width": settings.width, "right": settings.right, "back": back, "forward": forward });
        let _ = w.bar.evaluate_script(&format!("render({data})"));
    }

    fn key(&mut self, target: &Target, wid: WindowId, key: &str) {
        let n = self.wins[&wid].tabs.list.len();
        let active = self.wins[&wid].tabs.active;
        match key {
            "new" => self.new_tab(wid, HOME),
            "close" => self.close_tab(wid, active),
            "next" => self.activate(wid, (active + 1) % n),
            "prev" => self.activate(wid, (active + n - 1) % n),
            "reopen" => self.reopen_in(target, wid, 0),
            // Ctrl+9 is always the last tab, as in browsers.
            k if k.starts_with("tab") => {
                if let Ok(d) = k[3..].parse::<usize>() {
                    self.activate(wid, if d == 9 { n - 1 } else { d.saturating_sub(1).min(n - 1) });
                }
            }
            _ => {}
        }
    }

    fn new_tab(&mut self, wid: WindowId, url: &str) {
        let Some(w) = self.wins.get_mut(&wid) else { return };
        let i = w.tabs.push(url);
        self.activate(wid, i);
    }

    fn script(&self, wid: WindowId, js: &str) {
        if let Some(wv) = self.wins[&wid].shown.and_then(|id| self.live.get(&id)) {
            let _ = wv.evaluate_script(js);
        }
    }

    /// Reloads what is on screen in Screenhall's window.
    pub fn reload(&mut self) {
        if let Some(id) = self.wins.get(&self.host).and_then(|w| w.tabs.list.get(w.tabs.active)).map(|t| t.id).filter(|id| self.live.contains_key(id)) {
            self.renew(id);
        }
    }

    fn show_tip(&mut self, wid: WindowId, tip: Tip) {
        let w = &self.wins[&wid];
        // A page in the picture-in-picture window is not beside the list.
        let page = w.shown.filter(|&id| self.floating != Some(id)).and_then(|id| Some((id, self.live.get(&id)?)));
        let Some((id, wv)) = page else {
            let _ = w.bar.evaluate_script("tipInside()");
            return;
        };
        let data = serde_json::json!({ "text": tip.text, "y": tip.y, "dpr": tip.dpr, "right": self.side().1, "close": tip.close.is_some() });
        let _ = wv.evaluate_script(&format!("({})({data})", TIP_OUT_JS.trim_end()));
        self.tipped = Some((id, tip.close));
    }

    fn hide_tip(&mut self) {
        if let Some(wv) = self.tipped.take().and_then(|(id, _)| self.live.get(&id)) {
            let _ = wv.evaluate_script(&format!("({})(null)", TIP_OUT_JS.trim_end()));
        }
    }

    /// The mouse left the list: the page keeps a tooltip with a close button while the mouse heads for it.
    fn leave_tip(&self) {
        if let Some(wv) = self.tipped.and_then(|(id, _)| self.live.get(&id)) {
            let _ = wv.evaluate_script(&format!("({})(false)", TIP_OUT_JS.trim_end()));
        }
    }

    fn bar_cmd(&mut self, target: &Target, wid: WindowId, cmd: BarCmd) {
        match cmd {
            BarCmd::Activate { i } => self.activate(wid, i),
            BarCmd::Close { i } => self.close_tab(wid, i),
            BarCmd::Mute { i } => {
                // The IsMutedChanged event redraws the bar.
                if let Some(wv) = self.wins[&wid].tabs.list.get(i).and_then(|t| self.live.get(&t.id)) {
                    if let Ok(core) = wv.webview().cast::<ICoreWebView2_8>() {
                        let _ = unsafe { core.SetIsMuted(!audio(wv).1) };
                    }
                }
            }
            BarCmd::Collapse => {
                self.cover_all();
                let mut s = self.sh.settings.borrow_mut();
                s.youtube.collapsed = !s.youtube.collapsed;
                let _ = self.sh.save_settings(&s);
                drop(s);
                self.layout_all();
                self.uncover_when_drawn();
                let _ = self.sh.proxy.send_event(Ev::SettingsChanged);
            }
            BarCmd::Width { width, done } => {
                let mut s = self.sh.settings.borrow_mut();
                s.youtube.width = width;
                s.youtube = s.youtube.clone().sanitized();
                drop(s);
                self.layout_all();
                if done {
                    // Also refreshes an open settings page, whose next save would bring the old width back.
                    let _ = self.sh.save_settings(&self.sh.settings.borrow());
                    let _ = self.sh.proxy.send_event(Ev::SettingsChanged);
                }
            }
            BarCmd::Move { from, to } => {
                self.wins.get_mut(&wid).unwrap().tabs.move_tab(from, to);
                self.render_bar(wid);
            }
            BarCmd::Detach { i, x, y } => self.detach(target, wid, i, x, y),
            BarCmd::New => self.new_tab(wid, HOME),
            BarCmd::Reopen { i } => self.reopen_in(target, wid, i),
            BarCmd::Paste => match clipboard_text().as_deref().and_then(model::youtube_link) {
                Some(url) => self.new_tab(wid, &url),
                None => {
                    let _ = self.wins[&wid].bar.evaluate_script("toast('No YouTube link in the clipboard')");
                }
            },
            BarCmd::Tip { tip: Some(tip) } => {
                self.hide_tip();
                self.show_tip(wid, tip);
            }
            BarCmd::Tip { tip: None } => self.hide_tip(),
            BarCmd::Leave => self.leave_tip(),
            BarCmd::Settings => {
                let _ = self.sh.proxy.send_event(Ev::Dock("settings:youtube".into()));
            }
            BarCmd::Back => self.script(wid, "history.back()"),
            BarCmd::Forward => self.script(wid, "history.forward()"),
            BarCmd::Reload => {
                if let Some(id) = self.wins[&wid].shown.filter(|id| self.live.contains_key(id)) {
                    self.renew(id);
                }
            }
            // Right click on a tab: shows it and reloads it.
            BarCmd::Rebuild { i } => {
                self.activate(wid, i);
                if let Some(id) = self.wins[&wid].shown.filter(|id| self.live.contains_key(id)) {
                    self.renew(id);
                }
            }
            BarCmd::Key { key } => self.key(target, wid, &key),
            BarCmd::Drawn { n } => self.drawn(n),
        }
    }

    /// Running tabs pick the new values up for their next video.
    pub fn settings_changed(&self) {
        let settings = self.sh.settings.borrow();
        let js = format!("window.__yt = {};", serde_json::to_string(&settings.youtube).unwrap());
        let zoom = settings.of(crate::model::youtube()).zoom;
        drop(settings);
        for wv in self.live.values() {
            let _ = wv.evaluate_script(&js);
            crate::set_zoom(wv, zoom);
        }
        self.layout_all();
    }

    fn set_fullscreen(&mut self, wid: WindowId, on: bool) {
        self.hide_tip();
        let w = self.wins.get_mut(&wid).unwrap();
        w.fullscreen = on;
        if wid == self.host {
            // Screenhall's window also follows F11 and the other services.
            let _ = self.sh.proxy.send_event(Ev::ApplyFullscreen);
        } else {
            w.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
        }
        self.layout(wid);
    }

    /// The page in tab `id` entered or left fullscreen.
    pub fn fullscreen(&mut self, id: u64, on: bool) {
        // A tab behind another one has no say; Screenhall's own tab may be hidden with all of YouTube.
        if let Some((wid, _)) = self.find(id).filter(|(wid, i)| self.wins[wid].tabs.active == *i) {
            self.set_fullscreen(wid, on);
        }
    }

    /// F11 in a window besides the host.
    pub fn toggle_fullscreen(&mut self, id: u64) {
        if let Some((wid, _)) = self.find(id) {
            let on = !self.wins[&wid].fullscreen;
            self.set_fullscreen(wid, on);
        }
    }

    /// After the place or width of the tab list changed.
    fn layout_all(&self) {
        for &wid in self.wins.keys() {
            self.layout(wid);
            self.render_bar(wid);
        }
    }

    /// Lays a still over every window with a tab on screen, so that a new width of the tab list shows
    /// at once and finished instead of page and scroll bar jumping there. One that is still up stays.
    fn cover_all(&mut self) {
        for (&wid, w) in &self.wins {
            if w.fullscreen || self.covers.contains_key(&wid) || !w.shown.is_some_and(|id| self.drawable(id)) {
                continue;
            }
            if let Some(still) = Still::new(&w.window) {
                self.covers.insert(wid, Cover { _still: still, n: 0, waiting: 0 });
            }
        }
    }

    /// Takes each still away once the tab list and the page beneath have drawn in their new width.
    fn uncover_when_drawn(&mut self) {
        let side = self.side();
        for (wid, c) in &mut self.covers {
            self.next_cover += 1;
            (c.n, c.waiting) = (self.next_cover, 0);
            let n = c.n;
            if let Some(w) = self.wins.get(wid) {
                let f = w.window.scale_factor();
                let page = w.shown.and_then(|id| self.live.get(&id));
                let bar = (&w.bar, bar_rect(w, side), format!("{{\"cmd\":\"drawn\",\"n\":{n}}}"));
                let page = page.map(|wv| (wv, content_rect(w, side), format!("{{\"drawn\":{n}}}")));
                for (wv, rect, message) in std::iter::once(bar).chain(page) {
                    let width = rect.size.to_physical::<u32>(f).width;
                    if wv.evaluate_script(&format!("({DRAWN_JS})({width}, '{message}')")).is_ok() {
                        c.waiting += 1;
                    }
                }
            }
            let p = self.sh.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(COVER_AT_MOST);
                let _ = p.send_event(Ev::Yt(YtEv::Uncover(n)));
            });
        }
    }

    /// The tab list or the page beneath the still with this number has drawn.
    pub fn drawn(&mut self, n: u64) {
        self.covers.retain(|_, c| {
            if c.n == n {
                c.waiting = c.waiting.saturating_sub(1);
            }
            c.n != n || c.waiting > 0
        });
    }

    pub fn layout(&self, wid: WindowId) {
        let Some(w) = self.wins.get(&wid) else { return };
        let side = self.side();
        let _ = w.bar.set_bounds(bar_rect(w, side));
        let r = content_rect(w, side);
        for t in w.tabs.list.iter().filter(|t| self.floating != Some(t.id)) {
            if let Some(wv) = self.live.get(&t.id) {
                let _ = wv.set_bounds(r);
            }
        }
    }

    /// Writes tabs, positions and windows, unless last session's windows were not opened yet.
    pub fn save(&self) {
        if self.saved.is_none() {
            self.write_session(0);
        }
    }

    /// Screenhall quits: windows closed right before it (taskbar "Close all windows") open again too.
    pub fn quit(&self) {
        if self.saved.is_none() {
            let ages: Vec<Option<f64>> = self.closed.iter().map(|c| c.at.filter(|_| c.tab_at.is_none()).map(|t| t.elapsed().as_secs_f64())).collect();
            self.write_session(model::burst_len(&ages, BURST_GAP));
        }
    }

    /// `reopening`: how many of the closed windows count as open.
    fn write_session(&self, reopening: usize) {
        let open = self.order.iter().filter_map(|wid| self.wins.get(wid)).map(|w| w.tabs.to_saved(window_bounds(w)));
        let session = Session {
            host: self.wins[&self.host].tabs.to_saved(None),
            windows: self.closed[..reopening].iter().rev().map(|c| c.saved.clone()).chain(open).collect(),
            closed: self.closed[reopening..].to_vec(),
        };
        let _ = crate::model::save_json(&self.sh.dir.join("youtube.json"), &session);
    }

    /// What yt_page.js reports: a shortcut or a navigation.
    pub fn page(&mut self, target: &Target, id: u64, key: Option<String>, nav: Option<String>, frame: Option<u64>) {
        if frame.is_some() && self.checks.get(&id).map(|c| c.0) == frame {
            self.checks.remove(&id);
        }
        let Some((wid, i)) = self.find(id) else { return };
        if let Some(url) = nav.filter(|u| model::allowed(u)) {
            self.wins.get_mut(&wid).unwrap().tabs.list[i].url = url;
            self.render_bar(wid); // the thumbnail follows the URL
        }
        match key.as_deref() {
            // The page only says that the button was pressed; which tab it closes is known here.
            Some("tip-close") => {
                let tab = self.tipped.filter(|t| t.0 == id).and_then(|t| t.1);
                self.hide_tip();
                if let Some((wid, i)) = tab.and_then(|t| self.find(t)) {
                    self.close_tab(wid, i);
                }
            }
            Some(k) => self.key(target, wid, k),
            None => {}
        }
    }

    pub fn handle(&mut self, target: &Target, ev: YtEv) {
        match ev {
            YtEv::Bar(wid, body) => {
                if self.wins.contains_key(&wid) {
                    if let Ok(cmd) = serde_json::from_str(&body) {
                        self.bar_cmd(target, wid, cmd);
                    }
                }
            }
            YtEv::Title(id, title) => {
                if let Some((wid, i)) = self.find(id) {
                    let tab = &mut self.wins.get_mut(&wid).unwrap().tabs.list[i];
                    tab.title = model::clean_title(&title);
                    self.render_bar(wid);
                }
            }
            YtEv::Named(id, title) => {
                if let Some((wid, i)) = self.find(id) {
                    let tab = &mut self.wins.get_mut(&wid).unwrap().tabs.list[i];
                    // The page itself may have named the tab meanwhile, or gone elsewhere.
                    if tab.title.is_empty() {
                        tab.title = title;
                        self.render_bar(wid);
                    }
                }
            }
            YtEv::Open(from, url) => {
                if let Some((wid, _)) = self.find(from) {
                    let tabs = &mut self.wins.get_mut(&wid).unwrap().tabs;
                    let at = tabs.open_background(&url);
                    let tab = &tabs.list[at];
                    fetch_titles(&self.sh.proxy, vec![(tab.id, tab.url.clone())]);
                    self.render_bar(wid);
                }
            }
            YtEv::State(id, json) => {
                let Some((wid, i)) = self.find(id) else { return };
                let Ok(s) = serde_json::from_str::<State>(&json) else { return };
                let tab = &mut self.wins.get_mut(&wid).unwrap().tabs.list[i];
                tab.time = s.t;
                if model::allowed(&s.href) {
                    tab.url = s.href;
                }
            }
            YtEv::Audio(id) => {
                if let Some((wid, _)) = self.find(id) {
                    self.render_bar(wid);
                }
            }
            YtEv::Checked(id, n) => self.checked(id, n),
            YtEv::Uncover(n) => self.covers.retain(|_, c| c.n != n),
            YtEv::Rebuild(id) => self.rebuild(id),
            YtEv::Failed(id, kind) => {
                crate::note(&self.sh.dir, &format!("tab {id}: page process failed, kind {}", kind.0));
                // What Microsoft advises: a crashed page reloads, a hanging one that the user looks
                // at is built anew (WebView2 repeats the report every few seconds while it hangs).
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                    if let Some(wv) = self.live.get(&id) {
                        let _ = wv.reload();
                    }
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE && self.drawable(id) {
                    self.renew(id);
                }
            }
            YtEv::Drop { tab, to, at } => {
                let at = at.trim().parse::<f64>().map_or(usize::MAX, |n| n.max(0.0) as usize);
                self.drop_on(tab, to, at);
            }
        }
    }

    /// Positions of every running tab (shown or playing in the background), then save.
    pub fn tick(&self) {
        let shown = self.wins.values().filter_map(|w| w.shown);
        let running: HashSet<u64> = shown.chain(self.awake.keys().copied()).chain(self.floating).collect();
        running.into_iter().for_each(|id| self.poll(id));
        self.save();
    }
}

/// What a tab is called in lists: its title, or its address until it has one.
fn name(t: &Tab) -> &str {
    if t.title.is_empty() { &t.url } else { &t.title }
}

fn window_bounds(w: &Win) -> Option<[f64; 4]> {
    if w.fullscreen || w.window.is_maximized() {
        return None;
    }
    if w.window.is_minimized() {
        return w.last.get();
    }
    let f = w.window.scale_factor();
    let pos = w.window.outer_position().ok()?.to_logical::<f64>(f);
    let size = w.window.inner_size().to_logical::<f64>(f);
    w.last.set(Some([pos.x, pos.y, size.width, size.height]));
    w.last.get()
}

fn clipboard_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    unsafe {
        OpenClipboard(None).ok()?;
        let read = || -> Option<String> {
            let h: HANDLE = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}

/// Titles for tabs that have no page yet (restored, or opened in the background), so the tab list
/// shows names instead of addresses. YouTube's oEmbed answers for videos and shorts, without a key.
fn fetch_titles(proxy: &tao::event_loop::EventLoopProxy<Ev>, tabs: Vec<(u64, String)>) {
    let tabs: Vec<_> = tabs.into_iter().filter(|(_, u)| u.contains("/watch?") || u.contains("/shorts/")).collect();
    if tabs.is_empty() {
        return;
    }
    let p = proxy.clone();
    std::thread::spawn(move || {
        for (id, url) in tabs {
            if let Some(title) = oembed_title(&url) {
                let _ = p.send_event(Ev::Yt(YtEv::Named(id, title)));
            }
        }
    });
}

fn oembed_title(url: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let out = std::process::Command::new(format!(r"{windir}\System32\curl.exe"))
        .args(["-sf", "--globoff", "--proto", "=https", "-m", "10", "--max-filesize", "65536", "--get"])
        .args(["--data-urlencode", &format!("url={url}"), "--data", "format=json", "https://www.youtube.com/oembed"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let title = v["title"].as_str()?.trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// The renderer process that draws the main frame `frame`.
fn renderer_of(infos: &ICoreWebView2ProcessExtendedInfoCollection, frame: u32) -> Option<u32> {
    let mut n = 0;
    unsafe { infos.Count(&mut n) }.ok()?;
    (0..n).find_map(|i| unsafe {
        let info = infos.GetValueAtIndex(i).ok()?;
        let process = info.ProcessInfo().ok()?;
        let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
        process.Kind(&mut kind).ok()?;
        if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER {
            return None;
        }
        let frames = info.AssociatedFrameInfos().ok()?.GetIterator().ok()?;
        let mut more = BOOL::default();
        while frames.HasCurrent(&mut more).is_ok() && more.as_bool() {
            let mut f = 0;
            if frames.GetCurrent().ok()?.cast::<ICoreWebView2FrameInfo2>().ok()?.FrameId(&mut f).is_ok() && f == frame {
                let mut pid = 0;
                process.ProcessId(&mut pid).ok()?;
                return Some(pid as u32);
            }
            frames.MoveNext(&mut more).ok()?;
        }
        None
    })
}

fn end_process(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let ok = TerminateProcess(h, 1).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}
