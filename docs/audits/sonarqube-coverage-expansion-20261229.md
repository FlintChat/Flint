# SonarQube Cloud coverage expansion

## Scope

This change is a dependent PR on PR #429. It keeps Secretless OIDC, the `Sonar way` Quality Gate, and the exact-SHA backend Cobertura import. The existing SonarQube workflow downloads coverage artifacts only when their producing workflow ran successfully for the same `head_sha`.

## Coverage sources

| Component | Producer | SonarQube format | Artifact validation |
|---|---|---|---|
| Python backend | `Backend` workflow | Cobertura XML | Normalizes container `/app` and `src/...` paths to repository paths |
| Rust | `ScreenShare` Linux headless job | LCOV from `cargo-llvm-cov` | Requires non-empty report with `SF:` entries |
| Kotlin and Java | `Android` JVM job | JaCoCo XML | Generates debug and release unit-test reports |
| C++ | `ScreenShare` native file-drop test | `llvm-cov show --show-branches=count` text | Requires a non-empty report and `compile_commands.json` |
| JavaScript / TypeScript | No application source or package manifest found | No report configured | No source coverage claim |

Coverage is never synthesized. A missing producer workflow or missing report leaves that language without coverage data and is reported as unavailable.

## Static-analysis additions

- Android JVM reports use separate main and test bytecode directories.
- Gradle dependency jars are supplied through wildcard `sonar.java.libraries` and `sonar.java.test.libraries` paths.
- CFamily uses `sonar.cfamily.compile-commands` and `sonar.cfamily.llvm-cov.reportPath`.
- Binary test assets remain outside the source-quality scope.

## Limitations

- Android instrumentation tests are not run by the existing JVM job. The JaCoCo reports cover the executed JVM unit-test variants.
- Slint has no SonarQube Cloud analyzer. Native Slint headless tests remain a separate validation signal.
- C++ coverage covers the native file-drop boundary test compiled by Clang. It does not represent every native dependency.
- The Rust LLVM coverage command now executes `real_ffmpeg_reads_private_ram_source_without_preview_spool`. The test previously failed before decoding because the RAM playback protocol whitelist omitted `pipe` even though the decoder input is explicitly `pipe:0`. The whitelist and its regression assertion were corrected in the follow-up native testing branch. Final CI status remains the source of truth for the instrumented run.
- Exact final percentages and test counts are filled from the completed GitHub Actions run and SonarQube MCP readback.

## Official references

- [SonarQube Cloud coverage overview](https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/test-coverage/overview)
- [JavaScript and TypeScript coverage](https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/test-coverage/javascript-typescript-test-coverage)
- [CFamily coverage parameters](https://docs.sonarsource.com/sonarqube-server/analyzing-source-code/test-coverage/test-coverage-parameters)

## Verified run for PR #430

Verified against commit `ea6fb581434293e3130f6ef9d2ce1aaa9864ce47`.

| Language/component | Source files in Sonar scope | Coverage artifact | Measured coverage | Tests |
|---|---:|---|---|---:|
| Python backend | 99 Cobertura classes | `backend-verification-52617692865-1` | 95.58% line, 88.10% branch | 545 |
| Rust | 91 LCOV source records | `sonar-coverage-screenshare-52617692908-1` | 62.64% line, branch data unavailable in LCOV | 141+ in instrumented screenshare library run, one FFmpeg test skipped only for instrumentation |
| Kotlin / Java JVM | 60 classes per JaCoCo report | `sonar-coverage-android-52617692828-1` | Debug JaCoCo 24.5% line, 22.5% branch; release 24.6% line, 22.6% branch | 374 local JVM tests, CI variants passed |
| C++ | 1 native boundary source in compile database | `sonar-coverage-screenshare-52617692908-1` | Report generated with `llvm-cov show`; PR metric unavailable because the C++ file is unchanged | native file-drop test passed |
| JavaScript / TypeScript | No application source or package manifest | none | unavailable | none |

SonarQube MCP readback for PR #430 reports 1,271 new-code ncloc, 1,498 lines, 55.4% aggregate coverage, 58.2% line coverage, 38.2% branch coverage, zero bugs, zero vulnerabilities, zero code smells, and Quality Gate `OK`. The PR component view is a new-code view and does not expose a per-language percentage for unchanged files.
