# Backend and helper coverage checkpoint

At bdfb9ae2 the [full main scan](https://github.com/FlintChat/Flint/actions/runs/53125519413)
reported 0% on the audit tooling and all 23 migration files. Backend already ran
audit unit tests, database upgrade, downgrade, re-upgrade and schema drift checks.
Those steps had no coverage collector. The application threshold remains 90%
on its own pytest report. No other producer or OIDC permission changes.

## Local validation

* Eighteen existing audit tests executed 892 lines and 224 branches in the parent
  process alone. Measuring the subprocesses as well captured 914 lines and
  235 branches with the same tests. These initial measurements used Coverage.py 7.18.1.
* The final 26 audit tests on the project version 7.15.1 recorded 953/1349
  lines and 252/412 branches. Offline CLI fixtures include expected negative
  results. The test runner reported success. No benchmark was run against a service.
* Nine new coverage tests exercise actual Cobertura output from temporary
  Python modules and the real scanner argument shell fragment. Mutated test
  inputs remain confined to temporary directories. The parser rejected
  duplicate files, repeated and out-of-bounds line numbers, stale source sets,
  missing hits and malformed XML. Missing backend XMLs block the scan.
* Alembic heads and branches were run from server under Coverage.py with a
  separate data file. This exercised path normalization for 23 files with 493
  line entries and no hit-count changes. Only the hosted database round trip
  can establish the actual execution counts.
* The nine existing release-version and merge-gate tests covered 115/161
  statements across those two helper modules in isolation.
* The Sonar scanner uses relative paths and validates the exact expected module
  sets. The audit configuration follows the [Coverage.py subprocess documentation](https://coverage.readthedocs.io/en/latest/config.html#run-patch).
  Raw data stays out of uploaded report directories.

## Summary

Measure existing backend audit and Alembic downgrade/re-upgrade executions, including Python child processes. Import both XML files from the same existing exact-SHA Backend artifact. Preserve the separate application coverage gate, migration checks, runner permissions and workflow triggers. Include the offline release-version and merge-gate suites in CI helper coverage. Add 17 regression tests covering report completeness, path binding, evidence handling, rejected identities and failed shards.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "backend",
      "command": "python -m coverage run --source=server/scripts/backend_audit -m unittest discover -s server/scripts/backend_audit && python -m coverage combine && python -m coverage xml --omit=\"*/test_*.py\" -o E:/Temp/flint-audit-locked.xml",
      "environment": "Python 3.12.13, Coverage.py 7.15.1, COVERAGE_RCFILE=server/scripts/backend_audit/coverage.ini, unique temporary COVERAGE_FILE",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-audit-locked.xml (26 passed, 953/1349 lines, 252/412 branches)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest scripts.tests.test_sonar_backend_audit scripts.tests.test_coverage_triggers scripts.tests.test_resolve_sonar_coverage scripts.tests.test_sonar_coverage_helpers scripts.tests.test_sonar_cfamily_scope",
      "environment": "Python 3.13 with Coverage.py 7.18.1 and Git Bash on PATH",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-audittest.log (39 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s screenshare/scripts -p test_release_version.py && python -m unittest discover -s screenshare/scripts -p test_merge_gate.py",
      "environment": "Python 3.13 via Coverage.py 7.18.1, local temporary files",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-ci-supplement.coverage (3 + 6 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/backend.yml .github/workflows/sonarqube.yml",
      "environment": "actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "local console (exit 0)"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "docker run --rm orbitchat-backend-test:ci alembic check",
      "environment": "Hosted CI with disposable PostgreSQL",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "Local Docker engine unavailable. Await existing Backend and Sonar jobs."
    }
  ],
  "limitations": [
    "Local offline Alembic heads/branches verified file mapping only. No local report is published or transferred to CI.",
    "Image labels, provider execution and import on the PR head must be checked in hosted CI."
  ]
}
```
