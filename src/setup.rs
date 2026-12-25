//! The window of the installer, and the one that stays while an update replaces Screenhall. Both run
//! as a process of their own from a temporary copy of screenhall.exe, because the installed one is
//! being written. Inno Setup (installer.iss) does the work, silently: it starts this window with
//! `--setup <the setup's path>`, and the window starts the setup again with /UI=1. For an update the
//! old Screenhall starts the window with `--swap` (see `Staged::hand_over`).

use crate::arrive::{self, Arrive, Signal};
use crate::{BG, fill, model, pin, script_json, themed};
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use tao::dpi::PhysicalPosition;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowExtWindows};
use tao::window::{Theme, Window, WindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::BOOL;
use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows};

pub const SETUP_HTML: &str = include_str!("setup.html");
/// Tells the `--swap` process what to do, as JSON.
pub const SWAP: &str = "SCREENHALL_SWAP";
/// A covered window goes on drawing: the update window has to be ready before it is seen.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion";
/// How long the new Screenhall may take until it shows itself. Then the window goes anyway.
const START: Duration = Duration::from_secs(20);

/// An update that is downloaded, as the old Screenhall hands it over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swap {
    /// The old Screenhall: its process and its exe.
    pub pid: u32,
    pub exe: PathBuf,
    /// The downloaded file: the setup, or the new portable exe.
    pub file: PathBuf,
    pub setup: bool,
    pub version: String,
    /// Left top corner of its update window in screen pixels.
    pub at: [i32; 2],
}

enum Job {
    /// The setup to run, and whether Screenhall is installed already.
    Install(PathBuf, bool),
    Swap(Swap),
}

/// What the user chose in the installer.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Wish {
    desktop: bool,
    pin: bool,
    updates: bool,
}

#[derive(Debug)]
enum SetupEv {
    Page(String),
    Progress(u8),
    /// The new version is in place: its exe.
    Done(Result<PathBuf, String>),
    /// The new Screenhall shows the scene, or did not in time.
    Arrived,
}

/// Runs the window if this process was started for it. Never returns then.
pub fn main() {
    let mut args = std::env::args_os().skip(1);
    let job = match args.next().as_ref().and_then(|a| a.to_str()) {
        Some("--setup") => args.next().map(|file| Job::Install(file.into(), args.next().is_some_and(|a| a == "--installed"))),
        Some("--swap") => std::env::var(SWAP).ok().and_then(|s| serde_json::from_str(&s).ok()).map(Job::Swap),
        _ => return,
    };
    unsafe { std::env::remove_var(SWAP) };
    // Any code but 0 makes the setup show its ordinary pages, and the old Screenhall update as before.
    let Some(job) = job.filter(|_| wry::webview_version().is_ok()) else { std::process::exit(2) };
    run(job)
}

fn run(job: Job) -> ! {
    let pid = std::process::id();
    let dir = arrive::folder(pid);
    let _ = std::fs::create_dir_all(&dir);
    let event_loop = EventLoopBuilder::<SetupEv>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let big = matches!(job, Job::Install(..));
    let size = if big { arrive::BIG } else { arrive::SMALL };
    let window = WindowBuilder::new()
        .with_title(if big { "Screenhall Setup" } else { "Screenhall update" })
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .with_theme(Some(Theme::Dark))
        .with_background_color(BG)
        .with_decorations(false)
        .with_resizable(false)
        .with_visible(false)
        .with_always_on_top(!big)
        .with_inner_size(size)
        .build(&event_loop)
        .expect("create setup window");
    round(&window);
    cloak(&window, true);
    match &job {
        Job::Swap(s) => window.set_outer_position(PhysicalPosition::new(s.at[0], s.at[1])),
        Job::Install(..) => centre(&window),
    }
    window.set_visible(true);

    let info = match &job {
        Job::Install(_, installed) => serde_json::json!({ "mode": "install", "installed": installed, "pin": pin::supported(), "updates": model::load_settings(&model::data_dir()).updates }),
        Job::Swap(s) => serde_json::json!({ "mode": "swap", "version": s.version }),
    };
    let mut ctx = WebContext::new(Some(dir.join("webview")));
    let p = proxy.clone();
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_html(page(&info))
        .with_background_color(BG)
        .with_bounds(fill(&window))
        .with_ipc_handler(move |req| {
            let _ = p.send_event(SetupEv::Page(req.body().clone()));
        })
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .build_as_child(&window)
        .expect("create setup page");

    let js = move |script: String| {
        let _ = view.evaluate_script(&script);
    };
    let (mut wish, mut folder) = (Wish::default(), None::<PathBuf>);
    let (mut full, mut arrived, mut cancelled) = (false, false, false);
    let mut started = None::<Arrive>;
    let progress = dir.join("progress.txt");
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        // The browser profile stays locked while the page lives, so the window must own it to the end.
        let _ = &ctx;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => js("press('x')".into()),
            Event::UserEvent(SetupEv::Page(msg)) => match msg.split_once(':').map_or((msg.as_str(), ""), |m| m) {
                ("painted", _) => {
                    cloak(&window, false);
                    match &job {
                        Job::Install(..) => window.set_focus(),
                        Job::Swap(s) => {
                            if let Some(ready) = Signal::new(pid, "painted") {
                                ready.set();
                            }
                            swap(s.clone(), progress.clone(), proxy.clone());
                        }
                    }
                }
                ("drag", _) => {
                    let _ = window.drag_window();
                }
                ("folder", _) => {
                    if let Some(picked) = pick(&window) {
                        let error = if writable(&picked) { "" } else { "Windows does not let you write there. Pick another folder." };
                        folder = Some(picked).filter(|_| error.is_empty());
                        let path = folder.as_ref().map_or(String::new(), |f| f.display().to_string());
                        js(format!("folder({}, {})", serde_json::json!(path), serde_json::json!(error)));
                    }
                }
                ("install", json) => {
                    if let Job::Install(setup, _) = &job {
                        wish = serde_json::from_str(json).unwrap_or_default();
                        (full, arrived, cancelled) = (false, false, false);
                        let _ = std::fs::remove_file(&progress);
                        let command = install_command(setup, &progress, &wish, folder.as_deref());
                        let (p, file) = (proxy.clone(), progress.clone());
                        std::thread::spawn(move || {
                            let done = execute(command, &file, &p);
                            let _ = p.send_event(SetupEv::Done(done));
                        });
                    }
                }
                // The setup takes a second or two and cannot be stopped halfway; what it did goes again.
                ("cancel", _) => cancelled = true,
                ("full", _) => full = true,
                ("open", _) => {
                    if let Job::Swap(s) = &job {
                        let _ = Command::new(&s.exe).spawn();
                    }
                    *flow = ControlFlow::Exit;
                }
                ("close", _) => *flow = ControlFlow::Exit,
                _ => {}
            },
            Event::UserEvent(SetupEv::Progress(part)) if !cancelled => js(format!("progress({part})")),
            Event::UserEvent(SetupEv::Done(done)) if cancelled => {
                if let Ok(exe) = done {
                    let _ = Command::new(exe.with_file_name("unins000.exe")).args(["/VERYSILENT", "/SUPPRESSMSGBOXES"]).status();
                }
                js("again()".into());
            }
            Event::UserEvent(SetupEv::Done(Ok(exe))) => {
                js("ready()".into());
                let at = window.inner_position().map(|p| [p.x, p.y]).unwrap_or_default();
                let (title, text) = match &job {
                    Job::Install(..) => ("Installing Screenhall".into(), "Screenhall opens in a moment"),
                    Job::Swap(s) => (format!("Installing Screenhall {}", s.version), "Screenhall opens again in a moment"),
                };
                let leftovers = match &job {
                    Job::Swap(s) if s.setup => vec![s.file.clone(), arrive::folder(s.pid)],
                    Job::Swap(s) => vec![arrive::folder(s.pid)],
                    Job::Install(..) => Vec::new(), // the user's own download
                };
                let from = Arrive { pid, at, big, title, text: text.into(), pin: wish.pin, updates: big.then_some(wish.updates), leftovers };
                window.set_always_on_top(true);
                // The new Screenhall may take the keyboard.
                let _ = unsafe { AllowSetForegroundWindow(u32::MAX) };
                match open(&exe, &from, proxy.clone()) {
                    Ok(()) => started = Some(from),
                    Err(e) => js(failed(&job, &e)),
                }
            }
            Event::UserEvent(SetupEv::Done(Err(e))) => js(failed(&job, &e)),
            Event::UserEvent(SetupEv::Arrived) => arrived = true,
            _ => {}
        }
        if arrived && full && started.is_some() {
            window.set_visible(false);
            if let Some(gone) = Signal::new(pid, "gone") {
                gone.set();
                // The event lives only as long as somebody holds it.
                std::thread::sleep(Duration::from_millis(500));
            }
            *flow = ControlFlow::Exit;
        }
    })
}

pub fn page(info: &serde_json::Value) -> String {
    themed(SETUP_HTML).replace("/*INFO*/ {}", &script_json(info))
}

fn failed(job: &Job, error: &str) -> String {
    let (title, button) = match job {
        Job::Install(..) => ("Screenhall was not installed", "Try again"),
        Job::Swap(_) => ("The update did not finish", "Open Screenhall"),
    };
    format!("failed({}, {}, {})", serde_json::json!(title), serde_json::json!(error), serde_json::json!(button))
}

fn hwnd(w: &Window) -> HWND {
    HWND(w.hwnd() as _)
}

/// Windows 10 has no rounded windows and refuses; then the corners are square.
pub fn round(w: &Window) {
    let _ = unsafe { DwmSetWindowAttribute(hwnd(w), DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4) };
}

/// A cloaked window is there and draws, but nobody sees it: no empty window while the page loads.
fn cloak(w: &Window, on: bool) {
    let _ = unsafe { DwmSetWindowAttribute(hwnd(w), DWMWA_CLOAK, &BOOL::from(on) as *const _ as _, 4) };
}

fn centre(w: &Window) {
    let Some(m) = w.primary_monitor().or_else(|| w.current_monitor()) else { return };
    let (at, screen, own) = (m.position(), m.size(), w.outer_size());
    w.set_outer_position(PhysicalPosition::new(at.x + (screen.width as i32 - own.width as i32) / 2, at.y + (screen.height as i32 - own.height as i32) / 2));
}

/// The folder for Screenhall the user picks; None if they close the dialog.
fn pick(w: &Window) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(hwnd(w))).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(own_folder)
    }
}

/// Screenhall gets a folder of its own in the picked one.
fn own_folder(picked: PathBuf) -> PathBuf {
    if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Screenhall")) { picked } else { picked.join("Screenhall") }
}

/// The setup runs without admin rights. `dir` itself may not exist yet.
fn writable(dir: &Path) -> bool {
    let Some(there) = dir.ancestors().find(|d| d.is_dir()) else { return false };
    let probe = there.join(format!("screenhall-{}.tmp", std::process::id()));
    std::fs::write(&probe, "").is_ok() && std::fs::remove_file(&probe).is_ok()
}

fn setup_command(setup: &Path, progress: &Path) -> Command {
    let mut c = Command::new(setup);
    c.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/CLOSEAPPLICATIONS", "/NORESTARTAPPLICATIONS", "/UI=1"]);
    // Inno Setup wants the quotes behind the equals sign.
    c.raw_arg(format!("/PROGRESS=\"{}\"", progress.display()));
    c
}

fn install_command(setup: &Path, progress: &Path, wish: &Wish, folder: Option<&Path>) -> Command {
    let mut c = setup_command(setup, progress);
    c.arg(if wish.desktop { "/TASKS=desktopicon" } else { "/TASKS=" });
    if let Some(dir) = folder {
        c.raw_arg(format!("/DIR=\"{}\"", dir.display()));
    }
    c
}

/// What the setup wrote so far: the percent done, and at the end "app=" with the path of the exe.
fn read_progress(text: &str) -> (Option<u8>, Option<PathBuf>) {
    let lines = || text.trim_start_matches('\u{feff}').lines().map(str::trim);
    let part = lines().filter_map(|l| l.parse::<u8>().ok()).last().map(|p| p.min(100));
    (part, lines().find_map(|l| l.strip_prefix("app=")).map(PathBuf::from))
}

/// Runs the setup to its end and reports its progress.
fn execute(mut command: Command, progress: &Path, proxy: &EventLoopProxy<SetupEv>) -> Result<PathBuf, String> {
    let mut child = command.spawn().map_err(|e| format!("Windows could not start the setup: {e}"))?;
    let mut shown = None;
    let status = loop {
        let done = child.try_wait().map_err(|e| e.to_string())?;
        let part = std::fs::read_to_string(progress).ok().and_then(|t| read_progress(&t).0);
        if part != shown {
            shown = part;
            let _ = proxy.send_event(SetupEv::Progress(part.unwrap_or(0).min(95)));
        }
        if let Some(status) = done {
            break status;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let exe = std::fs::read_to_string(progress).ok().and_then(|t| read_progress(&t).1);
    match exe.filter(|_| status.success()) {
        Some(exe) => Ok(exe),
        None => Err(format!("The setup stopped with code {}.", status.code().unwrap_or(-1))),
    }
}

/// Puts the new version in the place of the old one, once that has quit.
fn swap(s: Swap, progress: PathBuf, proxy: EventLoopProxy<SetupEv>) {
    std::thread::spawn(move || {
        crate::wait_for(s.pid, Duration::from_secs(15));
        let done = if s.setup {
            let mut c = setup_command(&s.file, &progress);
            c.arg("/UPDATE=1");
            execute(c, &progress, &proxy)
        } else {
            crate::update::replace(&s.exe, &s.file).map(|()| s.exe)
        };
        let _ = proxy.send_event(SetupEv::Done(done));
    });
}

/// Starts the new Screenhall and waits, in the background, until it shows the scene.
fn open(exe: &Path, from: &Arrive, proxy: EventLoopProxy<SetupEv>) -> Result<(), String> {
    let arrived = Signal::new(from.pid, "arrived");
    let mut child: Child = Command::new(exe)
        // Not in the folder of the setup, which could not be deleted then.
        .current_dir(exe.parent().unwrap_or(exe))
        .env(arrive::ENV, serde_json::json!(from).to_string())
        .spawn()
        .map_err(|e| format!("Windows could not start Screenhall: {e}"))?;
    std::thread::spawn(move || {
        let since = Instant::now();
        // It ends at once if another Screenhall runs already, which then comes to the front.
        while since.elapsed() < START && !matches!(child.try_wait(), Ok(Some(_))) {
            if arrived.as_ref().is_some_and(|a| a.wait(Duration::from_millis(50))) {
                break;
            }
        }
        let _ = proxy.send_event(SetupEv::Arrived);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_setup_writes() {
        assert_eq!(read_progress(""), (None, None));
        assert_eq!(read_progress("0\r\n12\r\n47\r\n"), (Some(47), None));
        assert_eq!(read_progress("0\r\n100\r\napp=C:\\Größe\\screenhall.exe\r\n"), (Some(100), Some(r"C:\Größe\screenhall.exe".into())));
        assert_eq!(read_progress("\u{feff}5\r\n1"), (Some(1), None), "half a line is a smaller number for a moment");
    }

    #[test]
    fn passes_the_choices_on() {
        let line = |wish: Wish, folder: Option<&Path>| format!("{:?}", install_command(Path::new("s.exe"), Path::new("p.txt"), &wish, folder));
        let both = line(Wish { desktop: true, ..Default::default() }, Some(Path::new(r"D:\My Apps\Screenhall")));
        assert!(both.contains("/TASKS=desktopicon") && both.contains(r#"/DIR="D:\My Apps\Screenhall""#), "{both}");
        let none = line(Wish::default(), None);
        assert!(none.contains("/TASKS=") && !none.contains("desktopicon") && !none.contains("/DIR"), "{none}");
        assert!(none.contains("/UI=1") && none.contains("/VERYSILENT"));
    }

    #[test]
    fn the_page_sends_what_we_read() {
        assert_eq!(serde_json::from_str::<Wish>(r#"{"desktop":true,"pin":false,"updates":true}"#).unwrap(), Wish { desktop: true, pin: false, updates: true });
    }

    #[test]
    fn screenhall_gets_its_own_folder() {
        assert_eq!(own_folder(r"D:\Apps".into()), PathBuf::from(r"D:\Apps\Screenhall"));
        assert_eq!(own_folder(r"D:\screenhall".into()), PathBuf::from(r"D:\screenhall"));
    }

    #[test]
    fn swap_survives_the_way() {
        let s = Swap { pid: 3, exe: r"C:\a b\screenhall.exe".into(), file: "n".into(), setup: true, version: "0.2.0".into(), at: [-5, 9] };
        assert_eq!(serde_json::from_str::<Swap>(&serde_json::json!(s).to_string()).unwrap(), s);
    }
}
