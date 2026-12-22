# Audit brief (read this first, every agent)

You audit Screenhall at `C:\Users\Bartis\Desktop\coding\projects\privat-projects\lounge`:
a Windows desktop app in Rust (tao 0.38, wry 0.58, webview2-com 0.39, windows 0.62) that shows
streaming services (Netflix, Prime, YouTube, Spotify, ...) in one window, one WebView2 per
service, with a dock window, picture in picture, a mini player, YouTube tabs and self-update
from GitHub releases. UI pages are plain HTML/JS embedded with include_str (src/*.html,
src/media.js, src/page.js, src/yt_page.js). Single user on their own PC; the repo is public
(MIT) and others can install the releases. Read README.md and
docs/superpowers/specs/2026-12-17-screenhall-design.md for architecture.

## Hard rules
- READ-ONLY. Never edit, create or delete files in the repo, never run git commands that
  change anything. Read-only commands are fine: grep, reading files. Do not build (the build
  needs a special script and would lock files).
- FORBIDDEN: never read .env files or anything under %LOCALAPPDATA%, ~/.ssh, ~/.config.
- Report only REAL defects with a concrete failure scenario: input/state -> wrong result,
  crash, data loss, security hole, broken contract, leaked resource, race. No style,
  naming, "could be cleaner", missing comments, or speculative "might".
- Every finding needs file:line and the evidence (the lines that are wrong and why).
- Follow the code across boundaries: Rust <-> page JS via IPC (window.ipc.postMessage and
  evaluate_script), Rust <-> files in the data folder, app <-> GitHub release assets and
  installer.iss.

## Bug shapes to look for on purpose
- Web pages of third parties (every service, YouTube) can post IPC messages: a message a page
  should not be able to send, or one that is trusted without the guard its siblings take.
- URLs from pages reaching curl.exe, shell open, file paths or JS strings built with format!.
- Self-update: values from GitHub (tag in the redirect header, downloaded file) used in paths,
  URLs or command lines; a failed or partial update leaving no working exe.
- WebView2 suspend/resume races (TrySuspend is async); hidden vs visible state.
- Small windows: picture in picture and the mini player can now be open at the same time
  (close_of/close_service/close_pip/close_mini in main.rs); state like yt.held/floating
  left stale.
- Settings and session JSON on disk: corrupt or old files, sanitizing, concurrent saves.
- Dock and window geometry with DPI scaling, multiple monitors, minimized windows.
- A guard N sibling call sites take and the N+1th does not.
- An error swallowed so a failure reads as success.

## Accepted / decided by the owner - do NOT report these
- Service logos are bundled in assets/icons (trademark note in README).
- Release binaries are not code signed.
- curl.exe from System32 is used for downloads (no HTTP crate).
- All WebViews share one profile and identical browser args (by design).
- --autoplay-policy=no-user-gesture-required is intended.
- Windows only.

## Already found by deterministic checks - do NOT report
- cargo clippy: 8x collapsible_if, 1x too_many_arguments. Build has no warnings, 30 tests pass.

## Severity
- critical: data loss, security hole, outage (app does not start or cannot update).
- important: a feature does the wrong thing for a realistic input, or a guard is missing.
- minor: real but narrow (rare edge case, wrong log, leak that heals itself).
