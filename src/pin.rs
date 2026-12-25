//! Pins Screenhall to the taskbar. Windows forbids that to installers: the running app has to ask,
//! with an ID (src/shortcut.rs) and in front, and Windows then asks the user itself.

use std::path::{Path, PathBuf};
use windows_future::{AsyncStatus, IAsyncOperation};
use windows::UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{PCWSTR, w};

/// The wish from the installer, kept until the onboarding is done.
const WISH: &str = "pin-to-taskbar";

const VERSION: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");

/// Before these updates of Windows 11 an app needs Microsoft's permission to ask.
fn open_to_all(build: u32, revision: u32) -> bool {
    build > 26200 || (build >= 26100 && revision >= 7705)
}

fn windows_version() -> Option<(u32, u32)> {
    let (mut text, mut size) = ([0u16; 16], 32u32);
    let (mut revision, mut four) = (0u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, VERSION, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        RegGetValueW(HKEY_LOCAL_MACHINE, VERSION, w!("UBR"), RRF_RT_REG_DWORD, None, Some(&mut revision as *mut u32 as _), Some(&mut four)).ok().ok()?;
    }
    let build = String::from_utf16_lossy(&text);
    Some((build.trim_end_matches('\0').parse().ok()?, revision))
}

/// Whether this Windows can pin apps like Screenhall at all.
pub fn supported() -> bool {
    windows_version().is_some_and(|(build, revision)| open_to_all(build, revision))
        && windows::core::factory::<TaskbarManager, ITaskbarManagerDesktopAppSupportStatics>().is_ok()
}

pub fn wish(data: &Path) {
    let _ = std::fs::write(data.join(WISH), "");
}

/// How often it asks Windows again, once every few seconds with Screenhall in front. A new app may
/// ask only after Windows has noticed its Start menu entry, which takes some seconds.
const TRIES: u32 = 24;

/// The wish on its way to Windows.
pub struct Pin {
    data: PathBuf,
    tries: u32,
    asked: Option<IAsyncOperation<bool>>,
}

impl Pin {
    /// Only if the user ticked it in the installer and Windows was not asked yet.
    pub fn new(data: &Path) -> Option<Pin> {
        data.join(WISH).exists().then(|| Pin { data: data.into(), tries: 0, asked: None })
    }

    /// Call it on the main thread, now and then, while Screenhall is in front. True once it is over.
    /// Windows asks the user itself, in a notification, and does the pinning.
    pub fn go_on(&mut self) -> bool {
        if let Some(asked) = &self.asked {
            match asked.Status() {
                Ok(AsyncStatus::Started) => return false,
                Ok(AsyncStatus::Completed) => return self.over(&format!("answer {:?}", asked.GetResults())),
                _ => {
                    crate::note(&self.data, &format!("pin to taskbar: {:?}", asked.ErrorCode()));
                    self.asked = None;
                    wish(&self.data);
                }
            }
        }
        self.tries += 1;
        if self.tries > TRIES || !supported() {
            return self.over("not allowed");
        }
        match request() {
            Ok(asked @ Some(_)) => {
                crate::note(&self.data, &format!("pin to taskbar: asked, try {}", self.tries));
                self.asked = asked;
                // The question stays in the notifications even when Screenhall is closed.
                let _ = std::fs::remove_file(self.data.join(WISH));
            }
            Ok(None) => {}
            Err(e) => crate::note(&self.data, &format!("pin to taskbar: {e}")),
        }
        false
    }

    fn over(&self, how: &str) -> bool {
        crate::note(&self.data, &format!("pin to taskbar: {how}"));
        let _ = std::fs::remove_file(self.data.join(WISH));
        true
    }
}

fn request() -> windows::core::Result<Option<IAsyncOperation<bool>>> {
    let taskbar = TaskbarManager::GetDefault()?;
    if taskbar.IsSupported()? && taskbar.IsPinningAllowed()? {
        return taskbar.RequestPinCurrentAppAsync().map(Some);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_where_windows_lets_every_app_ask() {
        assert!(!open_to_all(19045, 9999), "Windows 10");
        assert!(!open_to_all(22631, 9999));
        assert!(!open_to_all(26100, 7704) && open_to_all(26100, 7705));
        assert!(!open_to_all(26200, 7704) && open_to_all(26200, 7705));
        assert!(open_to_all(28000, 1));
    }

    #[test]
    fn a_wish_ends() {
        let dir = std::env::temp_dir().join(format!("screenhall-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Pin::new(&dir).is_none(), "nothing asked without a wish");
        wish(&dir);
        let mut pin = Pin::new(&dir).unwrap();
        pin.tries = TRIES;
        assert!(pin.go_on());
        assert!(Pin::new(&dir).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
