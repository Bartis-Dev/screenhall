# Screenhall: design

Screenhall was called "lounge" until the third round; older sections keep that name.

Status: approved by Bartis on 2026-12-17.
Items marked *(my call)* were proposed by Claude, not asked for by Bartis.

## Intent

One Windows desktop app that holds the streaming services Bartis uses, with a macOS-like dock at
the top to switch between them. It replaces browser tabs that eat RAM (seen on 2026-12-17: the
browser dropped from 10 GB to 5 GB after the Spotify tab was unloaded) and the Spotify desktop
app, which Bartis dislikes. If it proves itself, it later absorbs `tube`.

## Goals

- Netflix, Prime Video, Disney+, HBO Max, Spotify, and YouTube as a trial. Sign in once, stay
  signed in.
- Switching is instant, without a reload.
- A service that is paused when you leave it sleeps. One that is playing keeps playing.
- Playback of any service can be controlled from the dock.
- Less memory than the same services as browser tabs, proven by measurement.
- It looks premium and minimal: dark, one accent, quiet motion.

## Non-goals

- No own players, no downloads, no DRM workarounds, no ad blocking. Only the original sites.
- No search across services. No macOS or Linux.
- YouTube tabs stay in `tube`; here YouTube is one service with one page.

## Anti-goals

- A dock that gets in the way of the players' own controls.
- Trailers on browse pages that trigger picture-in-picture or stop the running film.

## Approaches

| Approach | Trade-off |
|---|---|
| **Own app on tube's base (chosen by Bartis)** | Lean and built around the dock; some code exists twice |
| Build it into tube | No duplicate code, but tab bar and dock are two concepts in one window |
| Throwaway dock prototype first | Settles the main risk early, but is built twice. Phase 1 below covers it |

Not considered further: Electron (ships its own Chromium, and stock builds have no Widevine).

## What was measured (2026-12-17, this PC, wry 0.58.2, WebView2 159)

- All six sites load. Widevine (software level) and PlayReady 2000 and 3000 are available,
  H.264 and HEVC. Sign-in and real playback were **not** tested.
- Spotify registers play, pause, next and previous with the browser's Media Session API; YouTube
  registers play, pause and seek. The four video services are unknown until signed in.

## Behaviour

### Window and dock

- The active service fills the window. No tab bar.
- The dock sits at the top: at the bottom it covered the players' controls (Bartis, after the
  first test). It slides down when the mouse rests for about 150 ms in a zone around the top
  centre, also in fullscreen, and hides when the mouse leaves it.
- A light bar with a faint glow marks the place. It fades after 6 s without mouse movement in the
  window (Bartis asked for 5 to 10 s).
- Icons magnify under the mouse. A dot marks a service that is playing, a dimmed icon one that
  sleeps or is not loaded.
- `+` adds a service by URL (name, URL, icon from the site). Right click: reload, remove.
- Ctrl+1..9 switches, F11 toggles fullscreen. `prefers-reduced-motion` turns magnification off.

### Leaving a service

| State when you leave | What happens |
|---|---|
| Paused, or only browsing | It is paused and sleeps (`TrySuspend`) |
| Video playing | It moves into the picture-in-picture window |
| Spotify playing | It keeps playing, sound only, no window |

### Picture-in-picture window

- A small borderless window that stays on top of other apps too *(my call)*, movable and
  resizable, with its last position remembered. A thin strip above the picture holds the buttons.
- **Expand**: back to full size in the main window.
- **Collapse**: picture gone, sound continues, controlled from the dock.
- **Close**: pause, then sleep.
- At most one at a time.

### Playback menu in the dock

- One row per service that is playing or was paused from here: cover or icon, title, play/pause,
  next and previous where the service offers them, volume, and "show picture" for a collapsed
  video.
- Spotify's row also stays while it is paused, so music can be resumed from any service.

### Several things at once *(my call)*

- Starting real playback in one service pauses the others.
- Browse pages are muted while something else is playing.

## How it is built

- Rust, tao, wry, webview2-com, same versions as `tube`. One WebView per service, created on first
  use, all sharing one profile in `%LOCALAPPDATA%\lounge`.
- Taken from `tube`: suspend and resume, fullscreen handling, single instance, session file,
  installer, self-update, release workflow.
- **Dock**: its own transparent, borderless window owned by the main window, with a local HTML
  page. A transparent WebView inside the main window would not show the sibling WebView behind it.
- **Picture-in-picture**: the service's own WebView is moved into the small window with
  `reparent`, which `tube` already does between windows without a reload. Injected CSS makes the
  main video fill it. Fallback if a service breaks: the browser's built-in picture-in-picture.
- **Playback control**: an injected script wraps `mediaSession.setActionHandler`, reports title,
  cover and state, and calls the site's own handlers. Fallback: `play()` and `pause()` on the
  main video element.
- **Real playback or trailer**: a small rule per service (player URL or player element). This is
  the part most likely to need care when a site changes; without a match, a service counts as
  browsing.
- Messages from pages are untrusted: only a fixed set of commands, length limits on text, and
  titles are inserted as text, never as HTML.
- Sign-in popups (Google, Apple, Facebook) open in a window of the same profile. Other foreign
  links go to the default browser.

## Risks

1. The dock over protected fullscreen video may flicker or hide the video. Blur behind the dock
   probably does not work there; then it is a translucent dark surface.
2. Protected video may stall or turn black when its WebView moves to another window.
3. A service may reject sign-in or limit quality inside WebView2.
4. A playing film costs about as much as in Edge (same engine). The savings come from sleeping.

## Phases

1. Window, six services, dock. **Stop: Bartis signs in and tests picture, quality and the dock
   over fullscreen video.** Risk 2 is checked here too, with a bare move to a second window.
2. Sleeping, picture-in-picture, sound only.
3. Playback menu, Spotify controls, adding services.
4. Measurement against the browser, then installer and updates.

## Done when

- Each service plays, sleeps and resumes at the same position without a reload.
- Film in picture-in-picture while browsing another service works for all four video services, or
  the exception is documented.
- Spotify can be controlled from the dock while another service is on screen.
- RAM and CPU of the whole process tree are measured, same content, browser against lounge, for:
  Spotify alone, one film, one film with all other services asleep.

Automated tests cover the pure logic (what happens on leave, who gets paused, host rules,
session file). The rest needs real accounts and is tested by hand.

## Second round (asked for by Bartis on 2026-12-17)

What he asked for: a settings page behind a gear at the right end of the dock, with a General tab
and one tab per service; YouTube rebuilt in lounge exactly as `tube` has it; hardware acceleration
as a switch; more services (Crunchyroll, Twitch "and more"); picture in picture without a
shortcut, as soon as you switch away from a playing film, with play/pause on hover; and for
Spotify a small window with cover, title, controls and a timeline to seek.

How it is built, and what replaced parts of the first design:

- **Settings** (`settings.html`, `settings.json`): shown inside lounge's window like a service.
  General: hardware acceleration, which services are in the dock, Start menu and autostart entry
  (taken from `tube`). Per service: what happens when you leave it while it plays (picture in
  picture, mini player, keep playing, pause) *(my call: one choice instead of several switches)*,
  zoom and reload. YouTube adds `tube`'s settings and the recently closed windows.
- **Hardware acceleration off** adds `--disable-gpu` for all WebViews. All WebViews of one profile
  need the same arguments, so it applies after a restart ("Restart now" starts the new process,
  which waits for the old one). Measured: WebGL renders with the Microsoft Basic Render Driver
  when off, with the graphics card when on.
- **Catalog** *(my call)*: 21 services; 8 in the dock by default, the rest off until switched on.
  The dock shrinks its tiles when there are many.
- **Picture in picture** (`media.js`, `float.rs`): replaces Ctrl+Shift+P. The service's WebView
  moves into a borderless window that stays on top and never takes the keyboard. The video and a
  control layer go into the page's top layer as popovers, so they cover the page however the
  player nests its video; playback does not stop. Hover: back to the service, sound only, close
  (pauses), play/pause; drag to move, corner to resize, the window keeps the picture's shape.
- **Mini player** replaces the playback menu in the dock: cover, title, artist, previous,
  play/pause, next and a timeline to seek. For music, for "sound only" and for a YouTube tab that
  plays in the background. Its close button hides it and the music goes on *(my call)*; the
  picture-in-picture close button pauses.
- **Real playback or trailer** is decided per kind of service: films count from 4 minutes or on a
  player URL, live services outside the home page, clip services when the sound is on, music
  always, YouTube on watch pages.
- **YouTube** (`youtube.rs`, `yt_model.rs`, `yt_bar.html`, `yt_page.js`): `tube`'s code, with
  lounge's window as the host of the first set of tabs. Its tabs and windows are saved in
  `youtube.json`; the windows of the last session open with the first visit to YouTube.
- lounge's window keeps its size and place.

Verified on 2026-12-17 with a test profile, driven over the DevTools protocol: picture in picture
with YouTube and a Twitch live stream (video keeps playing, hover buttons, sound only, back to
the service), mini player (play/pause, seek), settings, hardware acceleration and restart, YouTube
tabs on top and on the left, collapse, closing the last tab, restore of tab and position, window
place. Not verified: anything behind a sign-in (Netflix, Prime Video, Disney+, HBO Max, Spotify,
Crunchyroll), so neither DRM video in the small window nor seeking in Spotify. Crunchyroll's
player could not be seen without an account; if it sits in a frame of another domain, picture in
picture does not reach it yet.

## Third round (asked for by Bartis on 2026-12-18)

Decisions by Bartis: the name **Screenhall** (simple English, no reference to the dock), one public
repository under the MIT license, Windows only for now (WebKitGTK on Linux has no Widevine), and
the `tube` app removed completely (repository, brain project, local copy, install, data) once its
useful parts were taken over.

- **YouTube**: the tab list is always on the left; the "tabs on top" setting is gone. Its right
  edge is dragged to a width between 160 and 480 px, saved on release (`youtube.width`).
- **Main window**: at least 960 x 540 (a quarter of 1920 x 1080).
- **Dock**: on any edge, dragged by its frame; it snaps to the edge nearest to the mouse and to the
  mouse's place along it (`dock.edge`, `dock.at`), also settable in the settings. Icons are
  reordered by dragging (`order`, every service of the catalog). The frame grows with the
  magnified icons instead of letting them stick out *(my call: keep the frame, but make it fit)*.
- **Mini player**: pops in with a ring of light, a light sweep and twinkling stars; nothing of it
  with reduced motion.
- **Small windows inside the app or on top of all apps**, per group: "picture" (every service
  with video) and "music" (Spotify, YouTube Music, SoundCloud). Inside the app they are owned by
  the main window, stay within it and move with it *(my call: they start at its bottom right)*.
- **Logos**: none in the repository. `icons.rs` fetches each service's `favicon.ico` at the first
  start and the best icon its pages declare (media.js reports it) once a service is opened, and
  keeps them in `<data>\icons`. Without one the dock shows the first letter. HBO Max answers
  curl with 403, Crunchyroll and Plex have no `favicon.ico`: they show letters until opened.
- **From tube**: per-user Inno Setup installer, portable exe and a release workflow on tags;
  self-update (daily check plus Settings > Updates); the app icon (`assets/logo.svg`, new design:
  screens one behind the other, the front one playing); the WebView2 hint in the crash dialog;
  `SCREENHALL_LOG`. Not taken over: "Close all windows" and "a second start opens a new window".

Verified on 2026-12-18 with a test profile over the DevTools protocol: minimum window size, dock
on the left with its handle, reorder saved, edge change from the settings, icons downloaded (18 of
21 at the first start, YouTube's replaced by its declared icon), sidebar width (320 px, clamped to
480), mini player inside the app window (not on top, inside the window, follows it when it moves),
the arrival effect (frames at 200, 450, 700 ms), the update check ("No release found" while there
is none). Not verified: dragging the dock with the real mouse (only the snapping maths is unit
tested), the installer and an actual update (needs a first release).
