## Summary

Verify the receive slot and encoder watchdog with 19 Rust cases. Real I420 and I422 buffers cover native conversion, late cancellation, track replacement and room events. Watchdog cases cover the ten-second boundary, clock and counter behavior, reconnection, GPU metadata and stopping a failed stream. The original loop still stops on missing statistics after the deadline. No public API change.

Three receiver mutations failed as expected, including moving the cancellation check ahead of conversion. Three watchdog tests caught the inclusive deadline mutation. All mutations were reverted. Independent review covered locks, atomic ordering, timeout policy and integration boundaries. The combined Windows RTC filter passed 53 cases and ignored two existing SFU-only cases. LLVM line hits on changed executable lines were 157/173 (90.75%). This local result does not predict Sonar main coverage.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib --lcov --output-path E:/Temp/rtc07-combined.lcov -- rtc::",
      "environment": "Rust 1.98.0, Windows MSVC, synthetic WebRTC buffers. 53 passed, 2 ignored.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/rtc07-combined.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- rtc::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Local run did not exercise the actual room worker. See the attached hosted checks for Linux. Receiver evidence in docs/audits/coverage-rtc07.md. Local mutation receipts in E:/Temp/frtc07e and E:/Temp/fwatch07e."
  ]
}
```
