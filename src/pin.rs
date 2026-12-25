//! Pins Screenhall to the taskbar. Windows forbids that to installers: the running app has to ask,
//! right after something the user did, and Windows then asks the user itself.

use std::path::Path;
use windows::UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{HSTRING, PCWSTR, w};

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

/// Asks once, if the user ticked it in the installer. Call it on the main thread while Screenhall is
/// in front. The answer does not matter: Windows does the pinning.
pub fn ask(data: &Path) {
    if std::fs::remove_file(data.join(WISH)).is_err() || !supported() {
        return;
    }
    let asked = || -> windows::core::Result<bool> {
        let taskbar = TaskbarManager::GetDefault()?;
        let can = taskbar.IsSupported()? && taskbar.IsPinningAllowed()?;
        if can {
            let _ = taskbar.RequestPinCurrentAppAsync()?;
        }
        Ok(can)
    };
    crate::note(data, &format!("pin to taskbar: {}", asked().map_or_else(|e| HSTRING::from(e.message()).to_string(), |can| format!("asked {can}"))));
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
    fn asking_uses_up_the_wish() {
        let dir = std::env::temp_dir().join(format!("screenhall-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        wish(&dir);
        assert!(std::fs::remove_file(dir.join(WISH)).is_ok());
        ask(&dir);
        assert!(!dir.join("events.log").exists(), "nothing asked without a wish");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
