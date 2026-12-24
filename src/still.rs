//! A still of a window's content, laid over it while the pages beneath change size. Windows moves
//! a WebView at once, but its page draws in the new size a frame or more later; until then the old
//! picture stands at the new place, with its scroll bar pushed out of the window or left inside it.

use tao::{platform::windows::WindowExtWindows, window::Window};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ULW_OPAQUE,
    UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// Gone when dropped.
pub struct Still(HWND);

impl Still {
    /// Covers `over` with what it shows right now. Clicks go through. Returns once it is on screen.
    pub fn new(over: &Window) -> Option<Still> {
        let (at, size) = (over.inner_position().ok()?, over.inner_size());
        let (at, size) = (POINT { x: at.x, y: at.y }, SIZE { cx: size.width as i32, cy: size.height as i32 });
        if size.cx <= 0 || size.cy <= 0 {
            return None;
        }
        let owner = HWND(over.hwnd() as _);
        unsafe {
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let hwnd = CreateWindowExW(style, w!("STATIC"), None, WS_POPUP, at.x, at.y, size.cx, size.cy, Some(owner), None, None, None).ok()?;
            let still = Still(hwnd);
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let picture = CreateCompatibleBitmap(screen, size.cx, size.cy);
            let before = SelectObject(dc, picture.into());
            let drawn = BitBlt(dc, 0, 0, size.cx, size.cy, Some(screen), at.x, at.y, SRCCOPY).and_then(|_| {
                UpdateLayeredWindow(hwnd, None, Some(&at), Some(&size), Some(dc), Some(&POINT::default()), COLORREF(0), None, ULW_OPAQUE)
            });
            SelectObject(dc, before);
            let _ = DeleteObject(picture.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            drawn.ok()?;
            // Right above its window: below the dock, the small windows and other apps.
            let above = GetWindow(owner, GW_HWNDPREV).ok();
            SetWindowPos(hwnd, above, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW).ok()?;
            let _ = DwmFlush();
            Some(still)
        }
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
