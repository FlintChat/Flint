## Summary

Twenty-one headless Slint cases exercise contact-bound call errors, stale profile responses, late chat events, draft recovery, unread state, cleanup and callbacks. An explicit software window and controlled clock drive actual timers without sleeps. Two mutations allowed stale draft overwrite and wrong-peer call reset. Both assertions failed with exit 101 and the restored sources passed with one and four test threads.

Repeated the two negative controls separately on 2208f6f5. Each command failed exactly the targeted assertion with exit 101. Restored chat.rs byte-for-byte before repeating the four-thread suite (21/21 per target, exit 0). [Hosted verification of the original test sources](https://github.com/FlintChat/Flint/actions/runs/53190157722) passed. Local raw logs are not retained in the repository.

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
      "artifact": "docs/audits/coverage-chat08.md"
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
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --jobs 3 -- chat::event_tests::failed_send_restores_attachment_in_original_room_without_overwriting_newer_text --exact --test-threads=1",
      "environment": "Windows MSVC 1.98.0, isolated negative control on 2208f6f5. Replaced the draft text and attachment emptiness guard with true in chat.rs. The existing replacement text was overwritten.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-chat08.md",
      "reason": "Expected exit 101 on the controlled mutation, 0 passed and 1 failed. Restored sources verified separately."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --jobs 3 -- chat::event_tests::only_matching_call_failure_resets_live_session_and_returns_home --exact --test-threads=1",
      "environment": "Windows MSVC 1.98.0, isolated negative control on 2208f6f5. Removed peer ID matching from the active call failure guard in chat.rs. A stale event reset an unrelated call.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-chat08.md",
      "reason": "Expected exit 101 on the controlled mutation, 0 passed and 1 failed. Restored sources verified separately."
    }
  ],
  "limitations": [
    "The two binaries share the same 21 definitions. No network, physical devices or OS desktop used."
  ]
}
```
