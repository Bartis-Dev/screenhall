// Start menu and autostart entries are plain .lnk files in the user's Start menu folder.
// Windows search finds apps through the Start menu; Startup holds what starts at sign-in.
// The file itself is the setting, so nothing is stored in settings.json.

use std::path::PathBuf;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{HSTRING, Interface};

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

fn write(lnk: &std::path::Path) -> windows::core::Result<()> {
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
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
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
    let pinned = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Screenhall.lnk"));
    let links = [path("startmenu"), pinned, desktop().map(|d| d.join("Screenhall.lnk"))];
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
}
