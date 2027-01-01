## Summary

Twenty-one headless Slint cases exercise contact-bound call errors, stale profile responses, late chat events, draft recovery, unread state, cleanup and callbacks. An explicit software window and controlled clock drive actual timers without sleeps. Two mutations allowed stale draft overwrite and wrong-peer call reset. Both assertions failed with exit 101 and the restored sources passed with one and four test threads.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test emoji-rendering --jobs 3 -- chat::event_tests:: --test-threads=1",
      "environment": "Windows MSVC Rust 1.98.0, software window, 21 passed in each target",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-chat08.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test emoji-rendering --jobs 3 -- chat::event_tests:: --test-threads=4",
      "environment": "Windows MSVC Rust 1.98.0, four threads, 21 passed per target",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/chat08-parallel.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test emoji-rendering -- chat::event_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "The two binaries share the same 21 definitions. No network, physical devices or OS desktop used."
  ]
}
```
