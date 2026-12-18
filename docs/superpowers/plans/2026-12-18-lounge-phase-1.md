# lounge Phase 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Windows app that shows six streaming services, one per WebView, with a hover dock to
switch between them, ready for Bartis to sign in and judge picture, quality and dock.

**Architecture:** One tao main window with one wry WebView per service, created on first use and
sharing one profile. The dock is a second, transparent window owned by the main window. Pure
decisions live in `model.rs` and are tested; `main.rs` is the Windows glue.

**Tech Stack:** Rust 2024, tao 0.38.0, wry 0.58.2, webview2-com 0.39.1, windows 0.62.2, serde,
serde_json (the versions `tube` uses).

**Spec:** `docs/superpowers/specs/2026-12-17-lounge-design.md`

Phases 2 to 4 get their own plans: how picture-in-picture is built depends on what this phase
shows about moving protected video.

## Global Constraints

- Code, comments and docs in English. No em-dashes, no emojis.
- Data in `%LOCALAPPDATA%\lounge`, `LOUNGE_DATA` overrides it for test instances.
- Page messages are untrusted: fixed commands only.
- No commits: Bartis commits or asks for it.
- Build through `build.ps1` (SDK paths, as in `tube`).

## Review Focus

- The mouse crosses the bottom edge on its way to the taskbar: the dock must not pop up.
  (Task 1, `passing_through_does_not_open`)
- Another app covers the lower edge of lounge: hovering there must not open the dock.
  (Task 2, checked by window under the cursor; by hand)
- A sign-in link such as `https://accounts.google.com.evil.example/` must not count as a sign-in
  host. (Task 1, `popup_rules`)
- Ctrl+9 with six services must do nothing. (Task 1, `key_index`)
- Esc leaves the player's fullscreen: the window must return to its former size. (Task 2, by hand)

---

### Task 1: Project and pure logic

**Files:**
- Create: `Cargo.toml`, `.cargo/config.toml`, `.gitignore`, `build.ps1` (copied from `tube`)
- Create: `src/model.rs`, with its tests at the bottom
- Create: `assets/icons/{netflix,spotify,youtube}.svg`, `assets/icons/{prime,disney,hbo}.png`

**Interfaces, produced:**
- `struct Service { id, name, url, host, icon: &'static str }`, `const SERVICES: [Service; 6]` in
  the order Netflix, Prime Video, Disney+, HBO Max, Spotify, YouTube
- `enum Popup { SignIn, Here, External }`, `fn popup(service: &Service, url: &str) -> Popup`
- `fn key_index(key: &str) -> Option<usize>`: `"1"` to `"6"` to `0..=5`
- `struct Hover`, `fn step(&mut self, at_edge: bool, over_dock: bool, now: Instant) -> Option<bool>`:
  `Some(true)` = open, `Some(false)` = close
- `const DWELL: Duration` 150 ms, `const LINGER: Duration` 350 ms
- `data_dir()`, `load_json()`, `save_json()` as in `tube`

- [x] **Step 1: Write the failing tests**

```rust
passing_through_does_not_open: edge at 0 ms, away at 100 ms, edge at 200 ms -> always None
resting_opens_once:            edge at 0 ms -> None, at 150 ms -> Some(true), at 200 ms -> None
leaving_closes_after_linger:   open, away at 0 ms -> None, at 349 ms -> None, at 350 ms -> Some(false)
returning_keeps_it_open:       open, away at 0 ms, over the dock at 300 ms, away at 400 ms -> None at 700 ms
popup_rules:
  Spotify + https://accounts.google.com/o/oauth2          -> SignIn
  Spotify + https://accounts.google.com.evil.example/     -> External
  Spotify + https://appleid.apple.com/auth                -> SignIn
  Netflix + https://www.netflix.com/title/1               -> Here
  Netflix + https://notnetflix.com/                       -> External
  Netflix + about:blank                                   -> SignIn (popups often start empty)
key_index: "1" -> Some(0), "6" -> Some(5), "0", "7", "9", "x", "" -> None
```

- [x] **Step 2: Run them, expect failure.** `build.ps1`
- [x] **Step 3: Implement `model.rs`**
- [x] **Step 4: Run them, expect 6 passed**

### Task 2: Window, services, dock

**Files:**
- Create: `src/main.rs`, `src/page.js`, `src/dock.html`, `src/instance.rs` (from `tube`, names
  changed to `lounge`; a second start focuses the window)

**Interfaces, consumed:** everything from Task 1.

**Decisions:**
- Leaving a service hides it. While it plays it keeps running, otherwise `TrySuspend` (as in
  `tube`, polled every 5 s). Picture-in-picture follows in phase 2.
- `page.js` forwards Ctrl+1..9, F11 and Ctrl+Shift+P from the main frame, nothing else.
- Same-tab navigation is free over https, because sign-in and payment hop across hosts. New
  windows follow `popup()`: SignIn opens WebView2's own popup (keeps `window.opener`), Here loads
  in place, External goes to the default browser.
- Dock window: transparent, undecorated, owned, not focusable, centred at the bottom of the main
  window. A thread samples the cursor every 50 ms. The edge strip is the lowest 6 logical pixels
  of the main window and counts only if lounge is the window under the cursor.
- Dock look: dark translucent surface, rounded tiles of 52 px, up to 1.45x under the mouse with
  falloff to the neighbours, name above the hovered tile, a dot for the active service.
  `prefers-reduced-motion` turns magnification and sliding off.
- **Move test for risk 2:** Ctrl+Shift+P moves the active service into a bare 640 x 360 window
  that stays on top, and back.
- The last service is stored in `session.json` and opened at the next start.

- [x] **Step 1: Implement**
- [x] **Step 2: Build with `build.ps1`**, expect no warnings
- [x] **Step 3: Run with `LOUNGE_DATA` in a scratch folder** and check by screenshot: first service
  fills the window, dock opens at the edge and closes again, a click switches, Ctrl+digit switches,
  the move test works with a playing YouTube video without a reload

Result: all checked with the real mouse except the last point. Moving works with a loaded page; a
playing video was not tested (YouTube's consent page was in the way), so it is part of Task 3.
The very first run started slowly (dark page after 9 s, dock did not open). Five later runs, also
with fresh profiles, were fine (0.4 s in the three that were timed). Cause unknown; watch for it.
Not tested: fullscreen (F11 and player), suspend, Prime Video, Disney+ and HBO Max inside lounge.

### Task 3: Hand over for the sign-in test

- [x] **Step 1: Write `README.md`**: what it is, build, shortcuts, state of the phases
- [ ] **Step 2: Bartis signs in to each service** and notes per service: sign-in works, picture
  plays, quality, dock over fullscreen video, Ctrl+Shift+P while a film plays
- [ ] **Step 3: Record the results in the spec** and plan phase 2

### Follow-up after Bartis' first look (2026-12-17)

- Dock moved to the top, with a light bar as handle that fades after 6 s.
- F11 never worked: WebView2 keeps it from the page, so it is now taken from WebView2's
  `AcceleratorKeyPressed`. The page also had no keyboard after the start and Alt+Tab; the frame
  now passes the focus on.
- tao's `set_visible` activates the dock window and took the keyboard from the player. The dock is
  placed with `SetWindowPos` and `SWP_NOACTIVATE` instead. A window region (`SetWindowRgn`) is no
  alternative for shrinking it: it makes the transparent window opaque.
- Open: Bartis saw a "footer bar" in fullscreen on Netflix. Not reproduced: the window covers the
  taskbar from a normal and a maximized window, with the dock open too. Asked what it was.
