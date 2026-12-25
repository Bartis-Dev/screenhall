# Screenhall

Rules for every Claude that works in this repository.

## Patch notes

- Never release a version whose patch notes nobody agreed to. Whoever publishes the version, Dave or
  Bartis, reads them first and says yes. Requested by Dave on 2026-12-25.
- Patch notes are the version's section in `CHANGELOG.md` and the message of its tag (the release text).
- Show the person the full text, in their language if they ask, and wait for their answer. Do this before
  you push the tag `vX.Y.Z`: the tag publishes the release at once (`.github/workflows/release.yml`).
- A yes covers the text you showed. If a line changes afterwards, ask again.
- A pull request may add its line to `CHANGELOG.md` without asking; the yes is needed for the release.
