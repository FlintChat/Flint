# Rust transfer, audio and update recovery coverage

Base [#458](https://github.com/FlintChat/Flint/pull/458) at
`89c93bcbe43845027d3c1fe688bfadd6a7de6652`. [Main scan](https://github.com/FlintChat/Flint/actions/runs/53145889814)
took 16m34s. MCP and REST reported 75.0% overall, 75.4% line, 73.2% branch,
94.1% new code and gate OK. Remaining counts were 13786 lines and 2630
conditions. Compared to #457 there were 758 fewer missed lines and 104 more
missed conditions. Adding JavaScript and release tool measurements increased
the condition denominator by 390.

All three artifact heads matched. Backend 18404317696, Android 18404491894,
ScreenShare 18404771920. The scanner read all four Python XMLs, two JaCoCo
reports, JavaScript LCOV, Rust LCOV and C++ LLVM. CFamily used AutoConfig.
The two JavaScript implementation modules had 164/198 lines and 75/88
branches measured, and deploy reached 80.0% combined.

## Local Windows verification

This change adds 11 transfer integrity and error tests, nine CLI cases and
11 audio cases. The full stable workspace run used 1.98.0 and cargo-llvm-cov
0.9.4. The table covers src/ paths reported by LLVM, including any existing
inline test code. The processor confirmed 87 records under one worktree.

| Windows LLVM | Covered lines | Covered functions |
| --- | ---: | ---: |
| Earlier workspace at 3231e845 | 25884/35211 | 2567/3681 |
| Workspace before the last two audio checks | 26174/35230 | 2602/3684 |
| screenshare/src | 21257/28631 | 2195/3038 |
| update-helper | 1216/1877 | 111/157 |
| update-core | 2854/3484 | 251/355 |
| release-tool | 847/1238 | 45/134 |

The workspace executed 1358 passing tests across targets, with 20 existing
ignored cases. These counts include repeated modules. It gained 290 covered
lines and 271 fewer missed lines relative to the earlier measurement. The
transfer fixture uses a real loopback socket and temporary files. file_transfer.rs
reached 483/548 lines. Audio tests direct PCM to a child pipe and silence to
the null muxer. No host audio device, live service or real installation is used.

A separate Windows probe confirmed that the instrumented updater produced
a raw profile on a successful command but not on an error exit. Rejection
tests still verify the process result, error output and on-disk invariants.
The updater exit path and stable toolchain were left unchanged.
The stable workspace has no BRDA events, so Rust branch coverage is unavailable.

## Review verification

The final two tests verify reuse of an already attached PCM pipe through
the public write method and termination of the sound worker even when
the UI still owns a sender. No production source changed after the full
run. The focused result was 30 passed executions and one existing ignored
case, with zero failures. Windows compiled the Unix-only preview target
without running Unix callbacks. That path needs Linux CI.
The published CI result must be checked at the head SHA.

## Ring stop assertion

Review identified that starting the end sound could mask a missing stop.
The second ring now uses an isolated child process. The test waits for its
readiness signal, requests stop, then checks that the child's pipe reaches
EOF before requesting the next sound. All ten callback test executions
passed in the binary and the Windows call-sounds preview. A controlled
mutation that ignored event zero failed at the stop deadline with exit
101. After restoring the source, the same test exited 0 and the production
file matched HEAD. No asset was played.

## Summary

Add 31 tests for verified upload previews, metadata and body integrity, cancellation, updater CLI recovery and PCM delivery. Isolate audio transport using FFmpeg pipes and synthetic silence. Keep production players, update trust checks and CLI exit behavior. No workflow or analyzer changes.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rust-all05.lcov -- --test-threads=1",
      "environment": "Rust 1.98.0, synthetic media, dummy SDL drivers. Workspace at a4eb3a9e with the pending test name correction, before the final two audio assertions.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-rust-all05.log and flint-rust-all05.lcov (1358 passing executions and 20 pre-existing ignored)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib --bin screenshare --example app-sounds-preview --example call-sounds-preview --lcov --output-path E:/Temp/flint-audio05-final.lcov -- audio_playback:: call_sounds::callback_tests preview_integrity",
      "environment": "Windows, Rust 1.98.0, audio and transfer sources before the final ring-stop review",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-audio05-final.lcov (30 passing executions, one pre-existing ignored)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "source": "self-reported",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --example app-sounds-preview --example call-sounds-preview -- call_sounds::callback_tests",
      "artifact": "E:/Temp/flint-ring459.log (5 binary + 5 example executions passed)",
      "environment": "Rust 1.98.0, owned child process, dummy SDL drivers after ring-stop review",
      "result": "PASS"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "source": "self-reported",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --example call-sounds-preview -- call_sounds::callback_tests::completed_ring_repeats_until_stopped_then_end_sound_starts --exact",
      "artifact": "E:/Temp/flint-stop-restored.log (one passed after controlled mutation failed as expected)",
      "environment": "Rust 1.98.0, owned child process, dummy SDL drivers after ring-stop review",
      "result": "PASS"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 clippy --locked --workspace --manifest-path screenshare/Cargo.toml --all-targets --no-deps -- -D clippy::correctness",
      "environment": "Windows Rust 1.98.0, before the final two test-only additions",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-clippy05final.log (exit 0 with warnings)"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets",
      "environment": "Linux CI",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "Local verification was on Windows. Await hosted jobs including the Linux-only updater case."
    }
  ],
  "limitations": [
    "The focused run does not replace the full workspace result. Both are local evidence only. No real device, external service, install or publication.",
    "Stable LCOV omits Rust branches. On Windows, failed updater subprocesses did not emit profiles. Their behavior is checked independently."
  ]
}
```
