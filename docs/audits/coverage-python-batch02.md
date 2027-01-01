# Python coverage checkpoint, 2027-01-01

Base bd2a15dcd76f545e68d087200b261d3d711aae77. Windows Coverage.py counters for
release_gate.py, resolve_sonar_coverage.py and sonar_coverage_helpers.py only.
All three are already included in the CI Python report.

| Test stage | Covered statements | Covered branches |
| --- | ---: | ---: |
| Initial focused suites | 237/325 | 85/126 |
| First 13 tests | 315/325 | 120/126 |
| Final suites including seven trigger tests | 321/325 | 122/126 |

The final invocation ran 7 trigger, 21 release, 15 Sonar helper/scope and
8 resolver cases. It did not run the Linux publisher. These local counters
are independent of any post-merge measurement of overall project coverage.

After review, the same exact-SHA fixture now runs in both orders. A focused
`python -m unittest scripts.tests.test_resolve_sonar_coverage` passed all eight
cases. Temporarily substituting the first matching run and then the first
matching artifact in memory caused an assertion failure in each probe.
The normal resolver was never edited.

## Summary

Add 15 offline regression tests to the existing suites. Exercise the release verifier with disposable local Git history, exact PR identity, failed and incomplete checks, and invalid CLI calls. Verify rerun artifact handling, prevent accidental in-place overwrites and check Java/Kotlin source binding across two distinct JaCoCo variants. No workflow, analyzer or production changes.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "$env:PATH=\"E:\\Temp\\flint-cov-venv\\Scripts;C:\\Program Files\\Git\\bin;$env:PATH\"; $env:COVERAGE_FILE='E:/Temp/flint-ci-b2.coverage'; python -m coverage erase; if($LASTEXITCODE){throw 'erase'}; python -m coverage run --branch --source=.github/scripts,scripts -m unittest discover -s scripts/tests -p test_coverage_triggers.py; if($LASTEXITCODE){throw 'trigger'}; python -m coverage run --append --branch --source=.github/scripts,scripts screenshare/scripts/test_release_gate.py; if($LASTEXITCODE){throw 'release'}; python -m coverage run --append --branch --source=.github/scripts,scripts -m unittest discover -s scripts/tests -p 'test_sonar_*.py'; if($LASTEXITCODE){throw 'helper'}; python -m coverage run --append --branch --source=.github/scripts -m unittest discover -s scripts/tests -p test_resolve_sonar_coverage.py; if($LASTEXITCODE){throw 'resolver'}; python -m coverage report -m '--include=.github/scripts/release_gate.py,.github/scripts/resolve_sonar_coverage.py,scripts/sonar_coverage_helpers.py'",
      "environment": "Python 3.13, Coverage.py 7.18.1, Git Bash ahead of WSL on PATH",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-ci-b2.coverage (51 tests passed)"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python3 screenshare/scripts/test_release_gate.py && python3 -m unittest discover -s scripts/tests -p 'test_sonar_*.py' && python3 -m unittest discover -s scripts/tests -p test_resolve_sonar_coverage.py",
      "environment": "Linux hosted runner",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "No running Linux container engine on this workstation. Await hosted jobs."
    }
  ],
  "limitations": [
    "The local Git tests use controlled GitHub HTTP replies. They never publish or dispatch a release.",
    "The measured subset comprises three Python helpers only. Hosted results and main coverage are pending."
  ]
}
```
