# Security and quality evidence — 2026-12-27

## Scope

- CodeQL alerts #26 and #27 in `.github/workflows/release-after-green.yml`.
- Dependabot #314 for Pillow CVE-2026-137940.

## Automated checks

| Platform | Area | Command | Result |
| --- | --- | --- | --- |
| Windows 11 | Infrastructure | `python -m unittest screenshare.scripts.test_release_gate -v` | PASS, 6 tests |
| Windows 11 | Infrastructure | `uv run --with pyyaml python -c "import yaml; yaml.safe_load(open('.github/workflows/release-after-green.yml', encoding='utf-8')); print('workflow YAML parse: PASS')"` | PASS |
| Windows 11 | Backend | `server\\.venv\\Scripts\\python.exe -m pytest -q tests/unit/test_upload_validation.py tests/unit/test_upload_streaming.py` from `server` | PASS, 31 tests |
| Windows 11 | Backend | `server\\.venv\\Scripts\\python.exe -m unittest discover -s scripts/backend_audit -v` from `server` | PASS, 18 tests |
| Linux | Client/backend | Not run locally | NOT RUN — Windows workspace only; required CI remains the authoritative cross-platform check |

`git diff --check` passed. The workflow test verifies all five downstream protected jobs
checkout `${{ github.sha }}`, require the gate output to equal that SHA, and do not use
the gate output as a checkout ref.

## Dependency finding

Pillow 13.0.0 remains the lockfile version. GitHub reports no patched version for
Dependabot #314 and PyPI currently publishes 13.0.0 as latest. Flint has no
`PIL.ImageMath` import or call. The single-CVE `pip-audit` ignore remains explicit
and documented in `server/README.md`. The alert is intentionally still open until
a fixed release is published, locked, and verified.

## Limitations

- GitHub CodeQL has not rescanned this branch yet, so alert closure is pending the
  PR checks and the next default-branch scan.
- No production release or signing workflow was run by this PR.
