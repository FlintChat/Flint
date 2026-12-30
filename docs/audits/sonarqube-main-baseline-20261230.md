# SonarQube Cloud main baseline after PR #429 and PR #430

## Provenance

- Main merge commit `daa66de0a6160a37a4ab511c183e37b1b31b2d8c`
- SonarQube Cloud workflow run [52642343501](https://github.com/FlintChat/Flint/actions/runs/52642343501), attempt 2
- SonarQube CE task `AaLEYQoSVAaLItdvc5-q`, status `SUCCESS`
- SonarQube project `FlintChat_Flint`, organization `flintchat`
- Automatic Analysis remains disabled and the project uses `Sonar way`

## Baseline metrics

| Metric | Main value |
|---|---:|
| Analyzed files | 498 |
| Lines of code | 140343 ncloc |
| Total lines | 147232 |
| Coverage | 54.2% |
| Line coverage | 56.8% |
| Branch coverage | 38.3% |
| Violations | 94 |
| Bugs | 32 |
| Vulnerabilities | 52 |
| Security Hotspots | 0 |
| Code smells | 10 |
| Technical debt | 89 minutes |
| Cyclomatic complexity | 21113 |
| Cognitive complexity | 16870 |
| Duplicated lines | 1504 |
| Duplicated blocks | 74 |
| Quality Gate | OK |

## Languages in the main analysis

| Language | Files |
|---|---:|
| Python | 161 |
| Rust | 156 |
| Kotlin | 54 |
| XML | 65 |
| YAML | 23 |
| PowerShell | 11 |
| Shell | 11 |
| JSON | 9 |
| JavaScript | 2 |
| Java | 1 |
| Docker | 2 |

Slint remains outside SonarQube Cloud language analysis. The repository contains 36 Slint files, which continue to rely on native Slint/UI tests.

## Interpretation

The Quality Gate is `OK` because the current `Sonar way` conditions evaluate new code. The main branch still has 32 bugs and 52 vulnerabilities in its full-code inventory. These findings remain remediation work and are not hidden by the green new-code gate.
