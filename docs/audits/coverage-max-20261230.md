# Coverage expansion checkpoint — 2026-12-30

## Scope and baseline

This checkpoint is based on `origin/main` at `daa66de0a6160a37a4ab511c183e37b1b31b2d8c` and records the follow-up coverage iteration. The final source/config verification commit is `64ecf7b0b52baf0a977b4a3d1ee3f6555231408e`. This document-only correction follows that scan and does not change analyzed source.

The preceding verified main baseline was 54.2% overall SonarQube coverage. Component measurements were Python 95.58% line / 88.10% branch, Rust 62.64% line with branch data unavailable in the LCOV, Android JVM about 24.5% line / 22.5% branch, and C++ 93.75% line in the native file-drop report.

## Changes in this iteration

- Added Android instrumentation tests for `CaptureFence`, `FramePool`, RGBA row flipping, audio-processing settings, microphone dynamics, and high-pass reset behavior.
- Added Android preference migration edge tests for invalid JSON, clamping, and invalid palettes.
- Added JVM tests for notification preview/filter decisions, safe message-link parsing, attachment media classification, and bounded realtime batches, including malformed authorities, credentials, control characters, and ordinary text.
- Added Rust tests for updater validation, strict signed JSON parsing, network model boundaries, fingerprint chunk boundaries, and realtime sequencing/deduplication.
- Fixed RAM playback FFmpeg protocol configuration by allowing the explicit `pipe:0` input. The real decoder test is no longer skipped in the LLVM coverage job.

No production code was changed to hide untested paths, and no coverage report was synthesized.

## Local validation on Windows

| Command | Result | Evidence and limitation |
|---|---|---|
| `gradlew.bat --no-daemon :compose:app:testDebugUnitTest` | PASS | 25 actionable tasks, `BUILD SUCCESSFUL`, including `RealtimeBatchTest` |
| `gradlew.bat --no-daemon :compose:app:compileDebugAndroidTestKotlin` | PASS | 27 actionable tasks, instrumentation APK test sources compile |
| `gradlew.bat --no-daemon :compose:app:jacocoDebugUnitTestReport` | PASS | Report at `screenshare/android/kotlin/app/build/reports/jacoco/jacocoDebugUnitTestReport/jacocoDebugUnitTestReport.xml` |
| `cargo test --manifest-path screenshare/update-core/Cargo.toml --lib` | PASS | 14 tests passed |
| `cargo test` for the full `screenshare` crate | NOT RUN to completion | Existing Windows `webrtc-sys` build fails before tests because `absl/strings/internal/str_format/constexpr_parser.h` is unavailable |
| `cargo llvm-cov` locally | NOT RUN | `cargo-llvm-cov` is not installed on this Windows checkout; the Linux CI job remains authoritative |
| `:compose:app:connectedDebugAndroidTest` | NOT RUN | No connected emulator/device (`adb devices` empty) |

The local JaCoCo report after the added JVM tests measures 24.81% line and 23.42% branch coverage for the debug unit-test variant. This is a local report for the exact checkout and is not the aggregate SonarQube value.

## SonarQube and CI verification

The verified PR scan reports Quality Gate `OK` on the built-in `Sonar way` gate. The PR component view reports 98.8% new-code coverage, 59.8% aggregate PR coverage, 63.4% line coverage, 39.0% branch coverage, 0 bugs, 0 vulnerabilities, 0 code smells, 0 security hotspots, and 0.0% duplicated new-code lines. The main baseline remains 54.2% overall coverage, 56.8% line coverage, and 38.3% branch coverage. The final SonarQube run imported matching backend Cobertura, JaCoCo, Rust LCOV, and C++ artifacts.

The scanner imported Python Cobertura, two JaCoCo XML reports, Rust LCOV, and the C++ native report. Seven JaCoCo classes were not found in the analyzed source tree because the aggregate report contains classes from multiple modules. This is reported by the scanner and is not treated as full coverage for those classes.

## Quality safeguards

- Existing Secretless OIDC, `Sonar way`, CodeQL, CodeRabbit, GitGuardian, Dependabot, and coverage artifact SHA checks remain unchanged.
- The Rust LLVM workflow now runs the RAM playback decoder test. CI must still confirm that the Linux instrumented test passes with the corrected whitelist. The first PR run exposed three test-fixture compile errors in `updates.rs`; they were corrected before the next CI attempt. The following run exposed a duplicate deterministic event ID in the new realtime fixture, which was corrected by deriving the fixture ID from the sequence.
- Android instrumentation execution requires a configured emulator or physical device and remains a separate CI/platform signal.

## Next verification

After pushing this branch, run the required CI checks and use the exact run SHA to verify SonarQube metrics. Compare Android and Rust reports with the preceding baseline, and keep Rust branch coverage marked unavailable unless the actual LLVM pipeline emits trustworthy branch data.
