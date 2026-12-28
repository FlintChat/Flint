# Release request evidence — 2026-12-28

The change adds release markers under `screenshare/` and `screenshare/android/`
so the trusted private release workflow selects both desktop and Android. No
runtime source or signing identity changes are included.

Local checks

- `git diff --check` PASS.
- The public release gate classifies the two marker paths as `release=true`,
  `windows=true`, `linux=true`, and `android=true`.
- Hosted ScreenShare, Android, CodeQL and Test Evidence checks are required
  before merge. They are the authoritative release prerequisites.

Linux and Windows local release builds were not run. The protected private
release workflow owns signing, publication and public-feed readback.
