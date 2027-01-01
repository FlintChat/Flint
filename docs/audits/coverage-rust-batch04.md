# Rust desktop coverage checkpoint, batch 4

The Windows rerun measured commit `3231e845f87eb7cebaf79a8de3cbc19b5e667e1d`
on base [#456](https://github.com/FlintChat/Flint/pull/456), 6d14c272. It includes
the updated device refresh worker, encoder startup and signaling rejection.
Cargo returned 0 with 1326 passed executions and 20 existing ignored cases.
This PR adds 99 distinct test definitions, including 39 beyond batch 3.
Multiple targets execute shared modules. Device lists and dialog choices
come from isolated fixtures. Real files, Slint callbacks, FFmpeg processes and
a rejecting loopback signaling endpoint exercise the application boundaries.

| Windows LLVM | Covered lines | Covered functions |
| --- | ---: | ---: |
| Batch 1 | 24002/35087 | 2385/3663 |
| Batch 3 | 25063/35119 | 2488/3671 |
| Initial batch 4 | 25668/35172 | 2543/3677 |
| Rerun 3231e845 | 25884/35211 | 2567/3681 |
| screenshare/src | 20972/28612 | 2161/3035 |
| update-core | 2853/3484 | 250/355 |
| update-helper | 1212/1877 | 111/157 |
| release-tool | 847/1238 | 45/134 |

The 87 LCOV source records all resolve within the batch 4 worktree. There
were 821 additional covered lines and 729 fewer missed lines from batch 3.
Inline Rust tests in src can affect these counters. The new tests themselves
live in separate support files. No branch or region estimate was inferred.

The earlier flint-rust-all04.lcov report came from the working tree at
98b7a215 with the pending conversation-switch test. It predates renderer
cleanup, asynchronous device discovery changes and the encoder startup
extraction. The later full 3231e845 run supersedes it and is the source of
the component rows above. Both reports used Rust 1.98.0 on Windows.

Device selection covers 345/473 lines, attachment downloads 128/152,
GPU encoder 387/813, theme editor 227/234 and sidebar images 248/274.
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
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rust-3231e845.lcov -- --test-threads=1",
      "environment": "Windows, 3231e845f87eb7cebaf79a8de3cbc19b5e667e1d, Rust 1.98.0, synthetic media",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-rust-3231e845.lcov (1326 passed executions, 20 ignored)"
    },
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
    "The first workspace measurement predates renderer cleanup, device refresh and encoder startup changes. Only the later full run at 3231e845 measures their combined state. CI generates its own exact-SHA reports.",
    "No physical capture, GPU encode, real update publication, system installation or live SFU. Stable Rust branch coverage is unavailable."
  ]
}
```
