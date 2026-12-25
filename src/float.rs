//! The two small windows: picture in picture, which holds a service's own WebView, and the mini
//! player, a page of Screenhall's own. Neither takes the keyboard from what the user does. Each
//! either stays on top of all apps, or (`inside`) lives in Screenhall's window: above it, kept
//! within it, and going behind other apps with it.

use crate::model::Media;
use crate::{BG, Ev, Shared, Src, Target, fill};
use tao::{
    dpi::LogicalSize,
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Theme, Window, WindowBuilder},
};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};

pub(crate) const MINI_HTML: &str = include_str!("mini.html");
const MINI: LogicalSize<f64> = LogicalSize::new(360.0, 120.0);
const PIP_WIDTH: f64 = 480.0;
pub const MARGIN: f64 = 24.0;

pub struct Pip {
    pub window: Window,
    pub src: Src,
    aspect: f64,
    /// The user is dragging the corner.
    pub sizing: bool,
    pub inside: bool,
}

pub struct Mini {
    pub window: Window,
    pub view: WebView,
    pub src: Src,
    pub inside: bool,
}

pub fn build(target: &Target, main: &Window, inside: bool, title: &str, size: LogicalSize<f64>, resizable: bool) -> Window {
    let mut wb = WindowBuilder::new();
    if inside {
        // An owned window stays above its owner and is minimized and hidden with it.
        wb = wb.with_owner_window(main.hwnd());
    }
    let window = wb
        .with_title(title)
        .with_theme(Some(Theme::Dark))
        .with_background_color(BG)
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_always_on_top(!inside)
        .with_skip_taskbar(true)
        .with_focusable(false)
        .with_resizable(resizable)
        .with_visible(false)
        .with_min_inner_size(if resizable { LogicalSize::new(240.0, 100.0) } else { size })
        .with_inner_size(size)
        .build(target)
        .expect("create small window");
    // Windows 10 has no rounded windows and refuses; then the corners are square.
    let _ = unsafe { DwmSetWindowAttribute(hwnd(&window), DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4) };
    window
}

fn hwnd(w: &Window) -> HWND {
    HWND(w.hwnd() as _)
}

fn work_area(m: HMONITOR) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut info) };
    info.rcWork
}

/// The free part of the screen the window is on: left, top, right, bottom.
pub fn screen(w: &Window) -> [i32; 4] {
    let r = work_area(unsafe { MonitorFromWindow(hwnd(w), MONITOR_DEFAULTTONEAREST) });
    [r.left, r.top, r.right, r.bottom]
}

/// Screenhall's window content in screen pixels.
pub fn client(main: &Window) -> RECT {
    let p = main.inner_position().unwrap_or_default();
    let s = main.inner_size();
    RECT { left: p.x, top: p.y, right: p.x + s.width as i32, bottom: p.y + s.height as i32 }
}

/// Shows the window at its last place, or at the bottom right of the screen Screenhall is on.
/// Inside Screenhall's window: at the bottom right of that window.
fn place(w: &Window, main: &Window, size: LogicalSize<f64>, at: Option<(f64, f64)>, inside: bool) {
    let f = main.scale_factor();
    let (width, height) = ((size.width * f) as i32, (size.height * f) as i32);
    let at = at.filter(|_| !inside);
    let known = at.map(|(x, y)| (x as i32, y as i32)).and_then(|(x, y)| {
        let m = unsafe { MonitorFromPoint(POINT { x: x + width / 2, y: y + height / 2 }, MONITOR_DEFAULTTONULL) };
        (!m.is_invalid()).then(|| (work_area(m), x, y))
    });
    let (area, x, y) = known.unwrap_or_else(|| {
        let area = if inside { client(main) } else { work_area(unsafe { MonitorFromWindow(hwnd(main), MONITOR_DEFAULTTONEAREST) }) };
        let margin = (MARGIN * f) as i32;
        (area, area.right - width - margin, area.bottom - height - margin)
    });
    let (x, y) = (x.min(area.right - width).max(area.left), y.min(area.bottom - height).max(area.top));
    let _ = unsafe { SetWindowPos(hwnd(w), None, x, y, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW) };
}

/// Moves a window that lives inside Screenhall's window along with it, and keeps it within it.
pub fn follow(w: &Window, main: &Window, dx: i32, dy: i32) {
    let (Ok(p), s, area) = (w.outer_position(), w.outer_size(), client(main)) else { return };
    let (width, height) = (s.width as i32, s.height as i32);
    let x = (p.x + dx).min(area.right - width).max(area.left);
    let y = (p.y + dy).min(area.bottom - height).max(area.top);
    let _ = unsafe { SetWindowPos(hwnd(w), None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE) };
}

/// Moves `w` off `other` when they overlap: above it if there is room, else beside it.
pub fn stack(w: &Window, other: &Window) {
    let (Ok(a), sa, Ok(b), sb) = (w.outer_position(), w.outer_size(), other.outer_position(), other.outer_size()) else { return };
    let (aw, ah, bw, bh) = (sa.width as i32, sa.height as i32, sb.width as i32, sb.height as i32);
    if a.x >= b.x + bw || b.x >= a.x + aw || a.y >= b.y + bh || b.y >= a.y + ah {
        return;
    }
    let gap = (MARGIN * w.scale_factor()) as i32;
    let (x, y) = if b.y - gap - ah >= 0 { (a.x, b.y - gap - ah) } else { (b.x - gap - aw, a.y) };
    let _ = unsafe { SetWindowPos(hwnd(w), None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE) };
}

impl Pip {
    pub fn new(target: &Target, main: &Window, inside: bool, src: Src, title: &str, aspect: f64, at: Option<[f64; 3]>) -> Pip {
        let aspect = if aspect > 0.2 { aspect } else { 16.0 / 9.0 };
        let mut width = at.map_or(PIP_WIDTH, |a| a[2]).clamp(240.0, 1600.0);
        if inside {
            // At most half of Screenhall's window, whatever size it had on top of other apps.
            width = width.min((main.inner_size().width as f64 / main.scale_factor() / 2.0).max(240.0));
        }
        let size = LogicalSize::new(width, width / aspect);
        let window = build(target, main, inside, title, size, true);
        place(&window, main, size, at.map(|a| (a[0], a[1])), inside);
        Pip { window, src, aspect, sizing: false, inside }
    }

    /// Gives the window the shape of the picture once the mouse let go of its corner.
    pub fn settle(&mut self, aspect: f64) {
        if aspect > 0.2 {
            self.aspect = aspect;
        }
        if self.sizing && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 {
            return;
        }
        self.sizing = false;
        let size = self.window.inner_size();
        let height = (size.width as f64 / self.aspect).round() as i32;
        if (height - size.height as i32).abs() > 2 {
            let _ = unsafe { SetWindowPos(hwnd(&self.window), None, 0, 0, size.width as i32, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE) };
        }
    }

    pub fn spot(&self) -> Option<[f64; 3]> {
        let p = self.window.outer_position().ok()?;
        Some([p.x as f64, p.y as f64, self.window.inner_size().width as f64 / self.window.scale_factor()])
    }
}

impl Mini {
    pub fn new(target: &Target, main: &Window, inside: bool, sh: &Shared, src: Src, icon: &str, at: Option<[f64; 2]>) -> Mini {
        let window = build(target, main, inside, "Screenhall mini player", MINI, false);
        let p = sh.proxy.clone();
        let view = WebViewBuilder::new_with_web_context(&mut sh.ctx.borrow_mut())
            .with_additional_browser_args(&sh.args)
            .with_html(crate::themed(MINI_HTML).replace("<!--ICON-->", icon))
            .with_background_color(BG)
            .with_focused(false)
            .with_bounds(fill(&window))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Mini(req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&window)
            .expect("create mini player");
        place(&window, main, MINI, at.map(|a| (a[0], a[1])), inside);
        Mini { window, view, src, inside }
    }

    pub fn render(&self, media: &Media, service: &str) {
        let (media, name) = (serde_json::to_string(media).unwrap(), serde_json::to_string(service).unwrap());
        let _ = self.view.evaluate_script(&format!("render({media}, {name})"));
    }

    pub fn spot(&self) -> Option<[f64; 2]> {
        let p = self.window.outer_position().ok()?;
        Some([p.x as f64, p.y as f64])
    }
}
