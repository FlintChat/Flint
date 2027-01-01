# Rust coverage checkpoint, 2027-01-01

Base f8571fa5894e8776b05df6075143fef93612e586 after [Android #451](https://github.com/FlintChat/Flint/pull/451).
The Windows run at c696bf28 preceded that Android-only synchronization.
The new cases include 21 for desktop chat and backend history, 8 for Slint selection,
8 for RTC fixtures, 6 for release integrity and 29 for the updater and Arch transactions.
See the focused reports for [history](backend-history-20270101.md), [chat](chat-state-20270101.md),
[selection](slint-selection-20270101.md) and [RTC](rtc-fixtures-20270101.md).

## Windows measurements

Sum of LCOV records for src/ and crate src/ paths under screenshare. The starting
report is a historical Windows run (flint-rust-442.lcov), not the Sonar baseline.
No branch data was inferred. Platform-specific lines and helper extraction
change denominators across measurements.

| Source | Earlier lines | Final lines | Final functions |
| --- | ---: | ---: | ---: |
| screenshare/src | 18317/28442 | 19196/28488 | 1990/3017 |
| update-helper | 1170/1877 | 1212/1877 | 111/157 |
| update-core | 2737/3480 | 2747/3484 | 239/355 |
| release-tool | 721/1238 | 847/1238 | 45/134 |
| Total | 22945/35037 | 24002/35087 | 2385/3663 |

The first full run failed at media.rs in the chat-preview example. The worker
was still loading after 30 sleeps of 50 ms, without a decoder error. The test
now pumps the actual UI until ready, an error, or the eight-second preview
budget. It still checks loading, content and callback results. The next run
at d33f2580 passed 1033 executions with 20 ignored and 23683 covered lines.
The final run includes 11 additional chat tests compiled into multiple targets.
The total of 1121 counts executions, not unique cases. LiveKit, private signing
and other environment-gated probes retain their existing prerequisites.

## Summary

Add 72 Rust tests for chat, history and attachment isolation, real headless Slint selection, synthetic RTC fixtures, update transactions, child process boundaries and release manifest verification. Keep the existing decoder assertions, wait for the real preview state within the preview timeout and bound the simultaneous stdout/stderr check. No CI or gate changes. See docs/audits/coverage-rust-batch01.md for aggregate counts and coverage-after-450.md for the verified main baseline.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --lcov --output-path E:/Temp/flint-batch03.lcov -- --test-threads=1",
      "environment": "Rust 1.98.0, FFmpeg and dummy SDL audio/video, 1121 test executions passed, 20 already ignored",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-batch03.lcov and E:/Temp/flint-batch03.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo test -j2 --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update-core --lib",
      "environment": "Linux, isolated unprivileged temporary tree, rustc 1.100.1",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "20 library tests passed, including 13 pacman cases at db5ab115"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo test -j2 --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test cli",
      "environment": "Linux, isolated disposable directories",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "10 CLI tests passed at f4e66acc"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo test -j2 --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test process_output --test restart_context",
      "environment": "Linux, offline tmp workspace before deadline adjustment",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "8 tests passed at 47324fab"
    }
  ],
  "limitations": [
    "Full Linux integration is pending hosted CI. No system install, live media service, device capture or real release publication.",
    "The initial Windows run failed in the chat-preview fixture while still loading. Both subsequent full runs passed after correcting the wait. Windows test counts include repeated targets and are not counts of unique tests.",
    "The stable Rust LCOV has no usable branch records. Windows results do not replace Linux or Sonar main metrics."
  ]
}
```
