## Summary

Fifteen desktop Rust tests use loopback responses and controlled synchronization to exercise malformed events, account epochs, stale receipts, compact reaction hydration, tombstones, snapshots and unread reconciliation. The local profile hit 82 previously missed backend.rs lines (including 55 in remote_event) plus 11 lines in reconciliation.rs compared with the combined Windows workspace at 2f4530fd. A controlled mutation removed receipt peer identity matching and failed the read-state assertion with exit 101. The source was restored before rerunning all cases.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +stable llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --lcov --output-path E:/Temp/flint-events08.lcov -- backend::realtime_event_tests:: --test-threads=1",
      "environment": "MSVC Rust 1.98.0, local loopback. 15 passed in 1.25s.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-events08.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare -- backend::realtime_event_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "No live server or external account. Local hits are not a hosted coverage estimate."
  ]
}
```
