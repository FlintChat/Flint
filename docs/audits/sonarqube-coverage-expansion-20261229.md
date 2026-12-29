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
- The Rust LLVM coverage command skips `real_ffmpeg_reads_private_ram_source_without_preview_spool` because that existing FFmpeg test fails only under LLVM instrumentation with `Media decoder failed`. The regular ScreenShare workflow still executes the test, and the skip is limited to the coverage run.
- Exact final percentages and test counts are filled from the completed GitHub Actions run and SonarQube MCP readback.

## Official references

- [SonarQube Cloud coverage overview](https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/test-coverage/overview)
- [JavaScript and TypeScript coverage](https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/test-coverage/javascript-typescript-test-coverage)
- [CFamily coverage parameters](https://docs.sonarsource.com/sonarqube-server/analyzing-source-code/test-coverage/test-coverage-parameters)
