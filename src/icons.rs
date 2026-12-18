//! Service logos. The repository ships no third-party logos: each service's own icon is fetched at
//! run time and kept in `<data>\icons`. First its favicon.ico, so the dock has something from the
//! first start; once a service's page loads, the best icon it declares replaces that (media.js
//! reports it). Without any, the dock shows the name's first letter.

use crate::model::SERVICES;
use std::os::windows::process::CommandExt;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_BYTES: &str = "1048576";
/// Services whose icon is being downloaded; any page can report icons, so one at a time each.
static BUSY: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

fn folder(data: &Path) -> PathBuf {
    data.join("icons")
}

/// The icon as a data URL, if one is cached.
pub fn url(data: &Path, i: usize) -> Option<String> {
    let bytes = std::fs::read(folder(data).join(SERVICES[i].id)).ok()?;
    Some(format!("data:{};base64,{}", mime(&bytes)?, crate::base64(&bytes)))
}

/// The icon as HTML for the mini player: the image or the first letter.
pub fn html(data: &Path, i: usize) -> String {
    match url(data, i) {
        Some(u) => format!(r#"<img alt="" src="{u}">"#),
        None => format!(r#"<span class="letter">{}</span>"#, SERVICES[i].name.chars().next().unwrap_or('?')),
    }
}

/// What the bytes are, judged by their first bytes. Anything else (an error page) is no icon.
fn mime(b: &[u8]) -> Option<&'static str> {
    let text = String::from_utf8_lossy(&b[..b.len().min(512)]).trim_start().to_ascii_lowercase();
    let svg = (text.starts_with("<svg") || text.starts_with("<?xml")) && text.contains("<svg");
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0, 0, 1, 0, ..] => "image/x-icon",
        [0xFF, 0xD8, ..] => "image/jpeg",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ if svg => "image/svg+xml",
        _ => return None,
    })
}

/// Only plain https addresses reach curl.
fn usable(url: &str) -> bool {
    url.starts_with("https://") && url.len() < 2048 && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Downloads `url` as the service's icon; keeps the old one if the download is no image.
/// Returns whether the icon changed.
fn fetch(data: &Path, id: &'static str, url: &str) -> bool {
    if !BUSY.lock().unwrap().get_or_insert_with(HashSet::new).insert(id) {
        return false;
    }
    let changed = download(data, id, url);
    BUSY.lock().unwrap().as_mut().unwrap().remove(id);
    changed
}

fn download(data: &Path, id: &str, url: &str) -> bool {
    let dir = folder(data);
    let src = dir.join(format!("{id}.src"));
    // Every address is tried once, so a broken one does not cost a download on each page load.
    if !usable(url) || std::fs::read_to_string(&src).is_ok_and(|s| s == url) || std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let _ = std::fs::write(&src, url);
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let out = Command::new(format!(r"{windir}\System32\curl.exe"))
        // --globoff: brackets and braces in a page's address must not become many downloads.
        .args(["-sfL", "--globoff", "--proto", "=https", "--proto-redir", "=https", "--max-filesize", MAX_BYTES, "-m", "20", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) if o.status.success() && o.stdout.len() <= 1 << 20 && mime(&o.stdout).is_some() => {
            // Written aside and renamed, so the dock never reads half an image.
            let tmp = dir.join(format!("{id}.tmp"));
            std::fs::write(&tmp, &o.stdout).is_ok() && std::fs::rename(&tmp, dir.join(id)).is_ok()
        }
        _ => false,
    }
}

/// At start, in the background: the favicon of every service that has no icon yet.
pub fn fetch_missing(data: PathBuf, done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let mut changed = false;
        for s in SERVICES.iter().filter(|s| !folder(&data).join(s.id).exists()) {
            let origin = s.url.split('/').take(3).collect::<Vec<_>>().join("/");
            changed |= fetch(&data, s.id, &format!("{origin}/favicon.ico"));
        }
        if changed {
            done();
        }
    });
}

/// The icon a service's page declares, in the background.
pub fn fetch_declared(data: PathBuf, i: usize, url: String, done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        if fetch(&data, SERVICES[i].id, &url) {
            done();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_and_https() {
        assert_eq!(mime(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(mime(&[0, 0, 1, 0, 1]), Some("image/x-icon"));
        assert_eq!(mime(b"<?xml version=\"1.0\"?><svg xmlns=..."), Some("image/svg+xml"));
        assert_eq!(mime(b"<!doctype html><title>404</title>"), None);
        assert_eq!(mime(b"<!doctype html><body><svg></svg>"), None, "an error page with an inline icon");
        assert_eq!(mime(b""), None);
        assert!(usable("https://www.netflix.com/favicon.ico"));
        assert!(!usable("http://example.com/a.png"));
        assert!(!usable("https://a.com/x -o C:\\evil"));
        assert!(!usable("file:///C:/Windows/win.ini"));
    }
}
