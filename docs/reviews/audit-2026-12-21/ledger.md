# Audit 2026-12-21 - ledger

Owner decisions (2026-12-21): option Quick, stop rule: one round, fix critical + important,
max 10 agents per workflow, models Sonnet for finders, verifiers and fixers, push/release
owner only. Ask the owner when a fix changes what users see. A UX/UI review and research on
missing services (incl. IPTV) run alongside as two separate Sonnet agents.

## Units
| id | tier | lines | clean rounds | status |
|---|---|---|---|---|
| U1-update | standard | 0.5k | 0 | open |
| U2-core | standard | 2.0k | 0 | open |
| U3-youtube | standard | 1.8k | 0 | open |
| U4-ui | standard | 1.2k | 0 | open |

## Runs (one line each, newest last)

## Rulings and deferred findings
- 2026-12-21 run R1 (wf_ebed9d61-312, 5 agents, 0.63M tokens, 4.4 min): 0 critical,
  0 important, 3 minor (3 confirmed + 0 contested); verify mode batched; clean: U4-ui.
  Stop rule (fix critical + important) met after round 1; the 3 minors are cheap and will be
  fixed directly.
- 2026-12-21 side agents: UX/UI review (Sonnet, 116k tokens) and services/IPTV research
  (Sonnet, 106k tokens); results summarized to the owner, decisions pending.
- 2026-12-22 fix pass (main session, no agents): R1-01 installer keeps a removed Start menu entry
  removed on update (installer.iss Check), R1-02 a failed settings save shows an error on the
  settings page instead of being dropped, R1-03 YouTube windows remember their last bounds while
  minimized. cargo test: 32 passed. Owner decisions taken: UX package "fixes + consistency" with
  accent #7c8cff, new services (waipu.tv, Zattoo, Pluto TV, MagentaTV, MagentaSport, Apple Music,
  Jellyfin with own server address), dock fullscreen button, window title per service for
  Bitwarden app autofill. Audit closed.
