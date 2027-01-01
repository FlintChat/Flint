# Rust desktop coverage checkpoint, batch 4

Base [#454](https://github.com/FlintChat/Flint/pull/454) bdfb9ae2.
This adds 33 cases beyond batch 3. The tests cover eight encoder decisions and
framing contracts, eight device transitions, six download cases, five palette
cases and six sidebar callbacks. Device snapshots are supplied without discovery.
The only substituted file-dialog operation selects a path inside a temporary
directory. Actual copying, persistence, decoding and callback dispatch are tested.

| Windows LLVM | Covered lines | Covered functions |
| --- | ---: | ---: |
| Batch 1 | 24002/35087 | 2385/3663 |
| Batch 3 | 25063/35119 | 2488/3671 |
| Batch 4 | 25668/35172 | 2543/3677 |
| screenshare/src | 20756/28573 | 2137/3031 |
| update-core | 2853/3484 | 250/355 |
| update-helper | 1212/1877 | 111/157 |
| release-tool | 847/1238 | 45/134 |

The 87 LCOV source records all resolve within the batch 4 worktree. There
were 605 additional covered lines and 552 fewer missed lines from batch 3.
Inline Rust tests in src can affect these counters. The new tests themselves
live in separate support files. No branch or region estimate was inferred.

The initial Windows run used the same production sources as the final commit.
The final renderer registration is shared by the theme, profile and sidebar
tests. The 42 affected executions passed on the updated version. Independent
review also prompted a regression test that changes conversations before the
pending remote file selection is dispatched.

Device selection covers 271/443 lines, attachment downloads 128/152,
GPU encoder 324/804, theme editor 227/234 and sidebar images 248/274.
Actual driver integration and display capture require appropriate hardware.

## Review verification

At e7a3948003dbabefa0b5d9967337b721ab19d819, the command below passed
all eight encoder protocol and six download controller tests on Windows.
This includes `switching_rooms_discards_the_pending_target_and_allows_the_next_request`,
which changed rooms before dispatch and checked that only the second destination
was used. The encoder test verifies options on their correct side of the FFmpeg
input boundary. See the same command in the structured evidence below.

```text
cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib --bin screenshare -- gpu_encoder::protocol_tests chat::downloads::controller_tests
```

## Follow-up after the initial Sonar gate

The first integrated PR measurement at 9c053ec8 had 63.7% new code coverage
(116/182 changed lines). Additional tests exercise real asynchronous refresh
and teardown, a real FFmpeg software H.264 encode/decode over pipes, an
unavailable encoder and a rejected LiveKit handshake on loopback. The FFmpeg
fixture disables lookahead because the access unit parser needs the next
delimiter to return the first complete frame. No production codec flags changed.

At aeb22e01 the Windows library and binary suites passed 401 executions,
with eight existing ignored cases. This focused report covers only those
two targets. devices.rs recorded 345/473, gpu_encoder.rs 387/813, rtc.rs
349/1779 and rtc_synthetic.rs 89/188 lines. The final focused rerun after
bounding the signaling subprocess passed 11 tests. These local runs do not
establish the result of the updated PR gate.

## Summary

Add 99 Rust test definitions covering account state, network and session errors, consent, updater recovery, Slint controls, devices, downloads and encoder protocols. The code changes isolate existing decisions and platform boundaries. Tests use loopback, disposable files and a headless software renderer. No workflow changes or new coverage exclusions. Separate evidence for the earlier iterations is in docs/audits/coverage-rust-batch02.md and coverage-rust-batch03.md.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rust-all04.lcov -- --test-threads=1",
      "environment": "Rust 1.98.0, SDL dummy audio/video, FFmpeg and synthetic media fixtures",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-rust-all04.lcov and flint-rust-all04.log (1320 passed executions, 20 already ignored)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test gui_zip_ui --example theme-preview -- profile_interactions sidebar_image:: theme_maker::",
      "environment": "Rust 1.98.0 after consolidating the shared test renderer",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-art04.log (25 + 8 + 9 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib --bin screenshare -- gpu_encoder::protocol_tests chat::downloads::controller_tests",
      "environment": "Windows, Rust 1.98.0, revision e7a3948003dbabefa0b5d9967337b721ab19d819",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-review455.log (8 encoder + 6 download controller tests passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 clippy --locked --workspace --manifest-path screenshare/Cargo.toml --all-targets --no-deps -- -D clippy::correctness",
      "environment": "Rust 1.98.0",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-clippy04final.log (exit 0 with warnings)"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml --workspace",
      "environment": "Linux CI",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "Local verification was on Windows. Await hosted jobs including the Linux-only paths."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "source": "self-reported",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib --bin screenshare --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rust-pr455-final.lcov -- --test-threads=1",
      "artifact": "E:/Temp/flint-rust-pr455-final.lcov (401 passed, 8 ignored at aeb22e01)",
      "environment": "Rust 1.98.0, synthetic media and local signaling",
      "result": "PASS"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "source": "self-reported",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- rtc::state_tests::signaling gpu_encoder::protocol_tests",
      "artifact": "E:/Temp/flint-live455.log (11 passed, including child timeout protection)",
      "environment": "Rust 1.98.0, synthetic media and local signaling",
      "result": "PASS"
    }
  ],
  "limitations": [
    "Full Windows coverage was collected before final cleanup of the shared test renderer. All three affected targets were retested separately after that change. JaCoCo and LCOV must be generated again by CI on the PR head.",
    "No physical capture, GPU encode, real update publication, system installation or live SFU. Stable Rust branch coverage is unavailable."
  ]
}
```
