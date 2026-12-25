// Start menu and autostart entries are plain .lnk files in the user's Start menu folder.
// Windows search finds apps through the Start menu; Startup holds what starts at sign-in.
// The file itself is the setting, so nothing is stored in settings.json.

use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, STGM_READWRITE};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify,
    SHGetKnownFolderPath, SetCurrentProcessExplicitAppUserModelID, ShellLink,
};
use windows::core::{HSTRING, Interface};

/// Who Screenhall is for the taskbar (AppUserModelID), the same in installer.iss. Without it Windows
/// does not let the app ask to be pinned.
const ID: &str = "BartisDev.Screenhall";

fn path(kind: &str) -> Option<PathBuf> {
    let programs = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs");
    match kind {
        "startmenu" => Some(programs.join("Screenhall.lnk")),
        "autostart" => Some(programs.join(r"Startup\Screenhall.lnk")),
        _ => None,
    }
}

pub fn exists(kind: &str) -> bool {
    path(kind).is_some_and(|p| p.exists())
}

/// Creates or removes the entry. The shortcut points at the running screenhall.exe.
pub fn set(kind: &str, on: bool) -> Result<(), String> {
    let lnk = path(kind).ok_or("unknown entry")?;
    if !on {
        return match std::fs::remove_file(&lnk) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    write(&lnk).map_err(|e| e.to_string())
}

fn write(lnk: &Path) -> windows::core::Result<()> {
    let exe = std::env::current_exe().map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
    let exe_h = HSTRING::from(exe.as_os_str());
    unsafe {
        // Already initialized by tao/WebView2 on this thread; this only adds a reference.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&exe_h)?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        link.SetIconLocation(&exe_h, 0)?;
        link.SetDescription(&HSTRING::from("Streaming services in one app"))?;
        identify(&link)?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

fn identify(link: &IShellLinkW) -> windows::core::Result<()> {
    let store: IPropertyStore = link.cast()?;
    unsafe {
        store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(ID))?;
        store.Commit()
    }
}

/// Gives a shortcut to `exe` the ID, if it has another or none. Says whether it changed.
fn adopt(lnk: &Path, exe: &Path) -> windows::core::Result<bool> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READWRITE)?;
        let mut target = [0u16; 1024];
        link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
        let target = String::from_utf16_lossy(&target);
        let ours = target.trim_end_matches('\0').to_lowercase() == exe.to_string_lossy().to_lowercase();
        if !ours || link.cast::<IPropertyStore>()?.GetValue(&PKEY_AppUserModel_ID)?.to_string() == ID {
            return Ok(false);
        }
        identify(&link)?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true)?;
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(HSTRING::from(lnk.as_os_str()).as_ptr() as *const _), None);
        Ok(true)
    }
}

fn taskbar() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

/// Tells Windows who this is. Call it before the first window. Shortcuts without the ID, from before
/// 0.1.14 or made by hand, get it first: else a pinned Screenhall would show up beside its own pin.
pub fn introduce() {
    let Ok(exe) = std::env::current_exe() else { return };
    let pins = taskbar().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten().map(|f| f.path());
    let links = [path("startmenu"), path("autostart"), desktop().map(|d| d.join("Screenhall.lnk"))];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for lnk in links.into_iter().flatten().chain(pins).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && p.exists()) {
            let _ = adopt(&lnk, &exe);
        }
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(ID));
    }
}

/// The user's desktop, wherever it was moved to (OneDrive, for example).
fn desktop() -> Option<PathBuf> {
    unsafe {
        let dir = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let path = dir.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(dir.0 as *const _));
        path
    }
}

/// Windows keeps the icon of an exe by its path, so after an update the taskbar and the desktop
/// can go on showing the old one. This makes them read it again.
pub fn refresh_icons() {
    let links = [path("startmenu"), taskbar().map(|d| d.join("Screenhall.lnk")), desktop().map(|d| d.join("Screenhall.lnk"))];
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        for item in std::env::current_exe().ok().into_iter().chain(links.into_iter().flatten()).filter(|p| p.exists()) {
            let item = HSTRING::from(item.as_os_str());
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(item.as_ptr() as *const _), None);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_a_shortcut_file() {
        let lnk = std::env::temp_dir().join(format!("screenhall-test-{}.lnk", std::process::id()));
        super::write(&lnk).unwrap();
        // .lnk files start with the 0x4C header size.
        assert_eq!(std::fs::read(&lnk).unwrap()[0], 0x4C);
        std::fs::remove_file(lnk).unwrap();
    }

    /// The ID is text in the file, in UTF-16.
    fn has_id(lnk: &std::path::Path) -> bool {
        let id: Vec<u8> = super::ID.encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::read(lnk).unwrap().windows(id.len()).any(|w| w == id)
    }

    #[test]
    fn old_shortcuts_get_the_id_once_and_others_stay() {
        use super::*;
        let lnk = std::env::temp_dir().join(format!("screenhall-old-{}.lnk", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(lnk.as_os_str()), true).unwrap();
        }
        assert!(!has_id(&lnk));
        assert!(!adopt(&lnk, Path::new(r"C:\other\screenhall.exe")).unwrap() && !has_id(&lnk));
        assert!(adopt(&lnk, &exe).unwrap() && has_id(&lnk));
        assert!(!adopt(&lnk, &exe).unwrap());
        write(&lnk).unwrap();
        assert!(has_id(&lnk) && !adopt(&lnk, &exe).unwrap());
        std::fs::remove_file(lnk).unwrap();
    }

    #[test]
    fn the_installer_uses_the_same_id() {
        let icons = include_str!("../installer.iss").lines().filter(|l| l.starts_with("Name: \"{auto") && l.contains(&format!("AppUserModelID: \"{}\"", super::ID)));
        assert_eq!(icons.count(), 2);
    }
}
