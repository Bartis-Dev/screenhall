# Run R1 findings (2026-12-21, batched verification)

0 critical, 0 important, 3 minor (all confirmed). Clean: U4-ui.

- R1-01 (U1-update, minor) installer.iss:46 - silent update re-creates the Start menu
  shortcut the user switched off. Fix: Check on the [Icons] entry, skip on update when absent.
- R1-02 (U2-core, minor) src/main.rs:172/666 - failed writes of settings.json/session.json are
  swallowed; settings page still shows "Saved". Fix: report the error to the settings page.
- R1-03 (U3-youtube, minor) src/youtube.rs:841 - minimized YouTube window saved with
  -32000 bounds; restored window loses size and place. Fix: skip bounds while minimized.
