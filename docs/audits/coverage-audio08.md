## Summary

Ten deterministic tests exercise PCM delivery through a Tokio duplex stream, actual closed-pipe errors, track state, cancellation, five-second reporting boundaries and error recovery without audio devices. The first local report recorded 40/158 lines and 3/8 functions for rtc_audio_metrics.rs. With the new tests and internal extraction it recorded 143/204 lines and 12/16 functions. The absolute number of missed lines fell by 57. Local changed-line hits were 102/113. A mutation changed the inclusive boundary and allowed stale recovery to clear a newer failure. Both guards failed, exit 101. The restored code passed and the inclusive boundary was rechecked after independent review.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib --lcov --output-path E:/Temp/faud08e/audio.lcov -- rtc::",
      "environment": "Windows MSVC 1.98.0. 44 passed, 2 SFU cases ignored.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/faud08e/audio08final.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib --features synthetic-media-tests -- rtc::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "No physical playback, recording or live SFU. Native track worker paths need integration testing. Mutations recorded in E:/Temp/faud08e/audio08mutant.json."
  ]
}
```
