<p align="center"><img src="assets/logo-256.png" width="96" alt=""></p>

# Screenhall

Your streaming services in one lean Windows app, with a dock to switch between them.

Every service is its original website in its own WebView2 (the engine of Microsoft Edge): your
account, your lists, the service's own player. Screenhall adds what a browser full of streaming
tabs lacks:

- A service you leave **goes to sleep** (no CPU, most of its memory freed) unless it still plays.
- A film that keeps playing when you switch moves into a **picture-in-picture** window; music goes
  into a **mini player** with cover, title, controls and a timeline.
- Starting something **pauses what played before**, and trailers on browse pages stay quiet.

The first start asks which services you use and puts them in the dock; skip it and you get
Netflix, Prime Video, Disney+, HBO Max, Crunchyroll, Twitch, YouTube and Spotify. Apple TV,
Paramount+, WOW, RTL+, Joyn, DAZN, ARD Mediathek, ZDF, ARTE, Plex, Kick,
YouTube Music, SoundCloud, Apple Music, the live TV of waipu.tv, Zattoo, Pluto TV, MagentaTV and
MagentaSport, and your own Jellyfin server can be switched on in the settings. Jellyfin asks for
the server's address (like `http://192.168.1.5:8096`) when you first open it.

## Install

Download from the [latest release](https://github.com/Bartis-Dev/screenhall/releases/latest):

- **`screenhall-setup-<version>.exe`** (recommended): installs for your user only, without admin
  rights, into `%LOCALAPPDATA%\Programs\Screenhall`, with a Start menu entry and a desktop icon.
  Uninstall it under Settings > Apps; it asks whether to delete your data as well.
- **`screenhall-portable-<version>.exe`**: the bare exe. Put it anywhere and start it. The
  settings can still add a Start menu entry and **Start with Windows**.

Both keep their data in the same place, so switching between them keeps your sign-ins.

Requirements: Windows 10 or 11 (x64) with the Microsoft Edge WebView2 runtime, which comes with
Windows 11 and current Windows 10. The exes are not code-signed, so SmartScreen may warn on the
first start ("More info" > "Run anyway").

Sign in once per service inside Screenhall; the sign-ins are kept.

## Use

| Action | How |
|---|---|
| Open the dock | rest the mouse on the light bar at the edge of the window |
| Switch service | click its icon, or Ctrl+1 to Ctrl+9 (outside YouTube) |
| Move the dock | drag its frame to any edge of the window and along it |
| Reorder the icons | drag an icon along the dock |
| Settings | the gear at the end of the dock |
| Fullscreen | the corners button at the end of the dock, F11, or the player's own button |
| Picture in picture | switch to another service while a film plays; hover it for the buttons |
| Mini player | the cover opens the service again, the cross hides the player and keeps playing; for Spotify, `+` adds the song to your Liked Songs |

What happens when you leave a service that plays is set per service: picture in picture, mini
player, keep playing, or pause. Picture in picture and the mini player can float on top of all
apps or stay inside Screenhall's window, separately for video services and for music.

### YouTube

YouTube gets the tab list of a browser on the left: drag its edge to make it wider or narrower,
collapse it to thumbnails, drag tabs out into windows of their own or onto another window's
list. The clock at the top lists recently closed tabs and windows, every tab comes back at the next
start, and the settings hold a default volume (can be switched off), quality and theater mode.

| Action | How |
|---|---|
| New tab | `+` or Ctrl+T; right click on `+` opens a copied YouTube link |
| Close tab | middle click on it, or Ctrl+W |
| Reload tab | right click on it, or F5 for the shown one |
| Switch tabs | Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1..9 |
| Reopen the last closed tab or window | Ctrl+Shift+T, or pick one under the clock above the tabs |

### Passwords with Bitwarden

The browser extension of a password manager cannot reach into Screenhall, but the Bitwarden
desktop app can type a login into it (app autofill, also called autotype; Windows only, needs
Bitwarden Premium). Bitwarden picks the login by the window title, which Screenhall sets to the
service you look at: `Netflix - Screenhall`.

1. In the Bitwarden desktop app: Settings > turn on **Enable app autofill** (older versions:
   **Enable autotype shortcut**).
2. Add a website (URI) to each login: `apptitle://Netflix`, `apptitle://Prime Video`, and so on,
   with the name as it stands in the dock.
3. In Screenhall, click into the service's username field and press Ctrl+Alt+B (or the shortcut
   you set in Bitwarden). It types username, Tab and password.

## Your data and the network

Everything stays on your machine, in `%LOCALAPPDATA%\Screenhall`: the browser profile with your
sign-ins, the settings, the open YouTube tabs, and `events.log`, a short local record of pages
that were put to sleep, hung or were rebuilt (it never leaves your machine). Delete that folder
to reset everything.

A YouTube tab that stops drawing (the picture stands still and clicks do nothing) is shown
again after a few seconds, and built anew at the same address if that does not help. YouTube tabs
are never put to sleep, and a reload always builds the page anew, so it is instant even when
the page hangs.

Screenhall itself connects to:

- the services you open, as any browser would;
- GitHub, at the start and every 6 hours, to look for a new version and read what it brings. Settings >
  Updates and the installer can turn that off; the button there still checks by hand.
  Nothing is installed without a click.

## Limits

- **Windows only.** A Linux version would have to use WebKitGTK, which has no Widevine, so most
  of these services would not play there.
- Protected films play the way each service allows it in WebView2 (quality included);
  Screenhall cannot change that.
- A service that plays its video in a frame from another site cannot go into picture in picture.

## Build

Needs Rust (stable, MSVC toolchain) and the Visual Studio Build Tools with the Windows SDK.

```
cargo test
cargo build --release
```

The exe lands in `target\release\screenhall.exe` (static C runtime, icon from `assets/`).
`build.ps1` does the same with the SDK paths set by hand, for machines where the Windows SDK is
installed but not registered. Build from PowerShell or cmd, not Git Bash, whose own `link`
shadows the MSVC linker.

For tests next to a running copy:

- `SCREENHALL_DATA=<folder>`: a separate instance with its own profile;
- `SCREENHALL_DEBUG_PORT=<port>`: the pages answer the Chrome DevTools protocol on that port, and
  all sound is muted;
- `SCREENHALL_LOG=1`: every message of the pages goes to `debug.log` in the data folder.

What a change brings goes into [CHANGELOG.md](CHANGELOG.md) with the change itself, in one short
line. Screenhall shows them in a small card that offers a new version, for every version since the
installed one. Who updated without that card sees them after the update.

Release: bump `version` in `Cargo.toml` (the tests fail if `CHANGELOG.md` has no section for it), commit, and push an annotated tag `v<version>` whose
message holds the release notes. `.github/workflows/release.yml` tests, builds, packs the
installer from `installer.iss` (Inno Setup) and publishes setup and portable exe with their
SHA-256.

## License

MIT, see [LICENSE](LICENSE).

Screenhall is an independent project and not affiliated with or endorsed by any of these
services. Their names and logos belong to their owners; the logos in `assets/icons` are included
only to label each service in the dock. The Jellyfin logo is by the Jellyfin contributors, under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
