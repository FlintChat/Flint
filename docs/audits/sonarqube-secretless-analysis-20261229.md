# SonarQube Cloud Secretless Analysis

Status: configuration prepared, hosted scan pending  
Branch: `chore/sonarqube-secretless-20261229`  
Project: `FlintChat_Flint` in organization `flintchat`

## Change summary

This branch replaces the incomplete automatic-analysis scope with a GitHub Actions CI-based scan.

- `sonar-project.properties` explicitly lists the monorepo source and test roots.
- `.github/workflows/sonarqube.yml` runs on `main`, same-repository pull requests, and manual dispatch.
- Authentication uses `SonarSource/sonarqube-auth-action` with GitHub OIDC. No `SONAR_TOKEN` secret is stored.
- The scanner uses `SonarSource/sonarqube-scan-action` and the bound project key `FlintChat_Flint`.
- The workflow downloads the matching successful `Backend` artifact by commit SHA and imports its existing `coverage.xml` when available.
- Fork pull requests skip the Sonar upload because GitHub does not grant `id-token: write` to fork jobs. This preserves the fork trust boundary.

The workflow pins `sonarqube-auth-action` v1.2.0 and `sonarqube-scan-action` v9.0.0 by commit SHA. The auth action's documented outputs are used for `organization` and `project-key`; its default `export-env: true` makes the short-lived `SONAR_TOKEN` available only to the immediately following scan step in this workflow.

## Before and after

| Measure | Before audit | Configured after this branch | Verification state |
|---|---:|---:|---|
| Sonar source files | 119 | 58 explicit source roots plus selected files | Local paths verified |
| Sonar tests roots | not configured | 11 explicit roots/files | Local paths verified |
| Sonar LOC | 9849 | pending hosted scan | Not claimed before scan |
| Sonar languages | C++, Java, Kotlin, XML | Rust, Python, Kotlin, Java, C++, XML, YAML, Docker where analyzers support them | Scanner run required |
| Slint | absent from Sonar results | 36 files present, no Sonar Slint analyzer | Explicit warning in workflow |
| Quality Gate | `NONE` | unchanged by this PR | Admin assignment required |
| Coverage | no Sonar coverage data | backend XML imported when matching CI artifact exists | Android and Rust remain unmeasured |
| PR analysis | no analyzed PRs | workflow configured for same-repository PRs | First PR run required |

The source scope includes `screenshare`, `server`, `infra`, `deploy`, contracts, workflows, CodeQL configuration, Dockerfiles and Gradle configuration. Test paths are separated from main sources. Inline Rust tests remain in their containing source files because the Rust analyzer does not provide a separate inline-test file model.

## Language compatibility

SonarQube Cloud lists C/C++, Docker, GitHub Actions, Java, Kotlin, Python, Rust, XML and YAML as supported analyzers. The workflow enables general YAML analysis and includes Dockerfiles in the source roots.

Slint is not a SonarQube Cloud language. The workflow counts `.slint` files and emits a warning. It does not pretend that Slint has been analyzed and does not fabricate a custom language mapping.

C++ scope contains `screenshare/tests/native_file_drop.cpp`. The workflow warns when no `compile_commands.json` exists. C/C++ analysis can therefore run with scanner defaults, while build-accurate C++ diagnostics may require a future compilation database produced by the native build.

## Coverage policy

The backend workflow already runs pytest with branch-aware coverage and uploads `backend-verification-*`. The Sonar workflow finds an artifact from the same commit and imports `coverage.xml` only when that artifact exists.

Rust coverage is explicitly not measured by the repository's existing test workflows. Android tests currently publish test results but no JaCoCo XML. This branch leaves both areas without coverage metrics. It does not run duplicate expensive suites and does not generate synthetic reports.

## Quality Gate and PR limitations

The SonarQube MCP audit returned `NONE` for the project Quality Gate. The built-in `Sonar way` gate exists, but this repository change cannot assign it because the MCP is read-only. An administrator must assign the gate in SonarQube Cloud before enforcement can be enabled.

The scanner uploads analysis without `sonar.qualitygate.wait`. This keeps the first rollout from turning an unassigned `NONE` gate into a misleading CI failure. After the administrator assigns the gate, a follow-up can enable fail-closed gate waiting.

Secretless Analysis requires all of the following.

1. The repository is bound to the `FlintChat_Flint` SonarQube Cloud project.
2. An organization administrator enables Secretless Analysis for GitHub Actions.
3. The job receives `id-token: write`.
4. The project is in the default EU SonarQube Cloud region.

The auth action receives the project key explicitly because the repository is treated as a monorepo. The exchanged token is project-scoped and short-lived.

The current SonarQube Cloud documentation states that public repositories are unlimited on the free/OSS path, while private Free organizations have a 50k LOC organization limit. The workflow does not hide source files to fit a private LOC cap. If `FlintChat/Flint` is private and the organization is on Free, full-repository analysis requires an administrative plan decision or a scoped public/open-source arrangement.

## Architecture limitations

The SonarQube Cloud scan is a language analyzer and quality measure pipeline. It is not a complete cross-language architecture graph for Flint. The repository contains Rust, Python, Kotlin, Java, Docker, YAML and unsupported Slint UI. Sonar cannot infer all runtime boundaries, FFI edges, IPC, LiveKit flows, database ownership or Android-to-Rust bridges as one sound graph.

Sonar's architecture/design features have separate product and language limitations. The workflow therefore treats architecture as a documented limitation and preserves the existing architecture and security documentation as the source for cross-language boundaries.

## Local validation performed

- `git fetch origin main` completed and the new worktree is based on `cf1033303605f98f1fbd70f425b80838c1a17ade`.
- SonarScanner CLI 6.0.0.4432 debug output explicitly discovered root `sonar-project.properties`. The local run stopped at the expected authenticated JRE/bootstrap request with HTTP 403 because no real OIDC or Sonar token exists outside GitHub Actions. No result was published.
- PR #429's first hosted SonarQube workflow reached OIDC authentication and failed with `Secretless analysis for GitHub Actions is not enabled for organization with key flintchat`. This is the remaining SonarQube administrator prerequisite.
- After Secretless Analysis became available, the hosted scanner reached the bound project and stopped on the next administrator prerequisite: `You are running CI analysis while Automatic Analysis is enabled`. The run imported the matching backend artifact when available, but no CI-based analysis was published.
- GitHub Actions selected-action policy now allows only `SonarSource/sonarqube-auth-action@*` and `SonarSource/sonarqube-scan-action@*`, while keeping GitHub-owned actions enabled and all other third-party actions disallowed.
- The existing automatic SonarCloud PR check is green but still reports the old 119-file C++/Java/Kotlin/XML scope. It is not evidence that the new CI-based monorepo scanner ran.
- All 58 source paths and 12 test paths in `sonar-project.properties` exist.
- The repository contains 207 Rust files, 327 Python files and 36 Slint files.
- No code, tests or release processes were run by this configuration-only change.
- A hosted SonarQube result is still required to confirm actual analyzer discovery, imported LOC, coverage, PR decoration and Quality Gate state.

## Administrative follow-up

1. Disable Automatic Analysis for `FlintChat_Flint` under **Administration → Analysis Method** before running the CI workflow. CI-based analysis and Automatic Analysis cannot run together.
2. Confirm `FlintChat/Flint` is bound to `FlintChat_Flint`.
3. Assign the built-in `Sonar way` Quality Gate or an approved equivalent. The current main status remains `NONE`.
4. Run this workflow on `main` and one same-repository pull request.
5. Read back the analyzer list, LOC, imported backend coverage and gate result.

## GitGuardian verification snapshot

The live GitGuardian source `FlintChat/Flint` reports 13 open incidents. I enumerated 92 present occurrences across those incidents without reading or printing secret values. All entries below remain open and publicly exposed in GitGuardian. No incident was resolved or ignored.

| Incident | Occurrences | Files or file groups |
|---:|---:|---|
| 34798320 | 61 | `compose.yaml`, `compose.test.yaml`, `compose.production.example.yaml` |
| 34798321 | 3 | `contracts/openapi.yaml` |
| 34798322 | 3 | `server/tests/integration/test_auth_api.py` |
| 37086334 | 2 | `client/tests/components/registration.test.tsx` |
| 38007263 | 6 | `client/docs/verification/native-*-results.json` |
| 38203150 | 2 | `server/tests/unit/test_auth_security.py` |
| 38203151 | 5 | `server/tests/unit/test_auth_security.py`, historical deploy script |
| 38205469 | 2 | `server/tests/unit/test_auth_security.py` |
| 43263540 | 1 | `screenshare/examples/login-preview.rs` |
| 43263541 | 2 | `screenshare/ui/profile.slint`, `screenshare/android/ui/profile.slint` |
| 43263542 | 2 | `client/tests/unit/registration.test.ts` |
| 43263543 | 1 | `screenshare/examples/login-preview.rs` |
| 43263544 | 2 | `client/tests/unit/api-client.test.ts` |

Test-file and historical tags are evidence for triage, not automatic false-positive decisions. The next remediation step is to inspect each incident's current location, determine whether the value is synthetic or active, rotate active values, and only then resolve or ignore with the appropriate owner decision.

## Official references

- [SonarSource Secretless Analysis action](https://github.com/SonarSource/sonarqube-auth-action)
- [SonarQube Cloud supported languages](https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/languages)
- [SonarQube Cloud subscription plans and LOC limits](https://docs.sonarsource.com/sonarqube-cloud/administering-sonarcloud/managing-subscription/subscription-plans)
- [SonarQube Cloud GitHub integration](https://docs.sonarsource.com/sonarqube-cloud/discovering-sonarcloud/integration-with-devops-platforms/github)
- [SonarQube Cloud analysis scope](https://docs.sonarsource.com/sonarqube-cloud/managing-your-projects/project-analysis/setting-analysis-scope/setting-initial-scope)

