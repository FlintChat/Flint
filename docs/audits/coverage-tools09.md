## Summary

Measure the two existing Linux ScreenShare script test steps and their Python children. Keep the same machine evidence and produce one Cobertura report in the existing SHA-bound artifact. Check all three mapped scripts and require the report whenever ScreenShare is required. No test replay in the scanner. Any resulting coverage change for these scripts is an import correction.

Four new regression tests. The local report from the two existing suites measured 342/461 lines and 116/190 branches, including headless-checks.py 149/181 lines, package-runtime.py 145/186 and task-report.py 48/94.

Independent review confirmed subprocess-only lines were hit. The follow-up relies on the installed coverage.py startup hook instead of overriding PYTHONPATH. The temporary configuration is scoped to the two measured test steps. The machine evidence records the checked-out head as sourceCommit separately from the GitHub event SHA. A repeat with the simplified configuration generated identical line and branch totals.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "node .github/scripts/test-evidence.mjs run screenshare/artifacts/ci/packager.json -- python -m unittest discover -s screenshare/scripts -p test_package_runtime.py -v",
      "environment": "Windows Python 3.13, coverage.py 7.18.1 with temporary startup configuration. 7 passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/live/screenshare-python.xml"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "node .github/scripts/test-evidence.mjs run screenshare/artifacts/ci/task-workflow.json -- python -m unittest discover -s screenshare/scripts -p test_task_workflow.py -v",
      "environment": "Windows Python 3.13, same coverage environment. 9 passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/live/screenshare-python.xml"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_sonar_*.py",
      "environment": "Windows Python, Git Bash, 34 passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/report.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_coverage_triggers.py",
      "environment": "Windows Python, Git Bash, 8 passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/report.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_resolve_sonar_coverage.py",
      "environment": "Windows Python, Git Bash, 8 passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/report.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/screenshare.yml .github/workflows/sonarqube.yml",
      "environment": "Windows actionlint 1.7.12.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09/report.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_sonar_*.py",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "node --test .github/scripts/test-evidence.test.mjs .github/scripts/verify-machine-evidence.test.mjs",
      "environment": "Windows, 32 passed after source SHA handling.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09-review/"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_sonar_screenshare_tools.py",
      "environment": "Pinned coverage 7.18.1. Four tests passed after startup simplification.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-tools09-review/live/screenshare-python.xml"
    }
  ],
  "limitations": [
    "Linux paths and the hosted scanner require CI verification. Windows line totals cannot be substituted for an actual main analysis."
  ]
}
```
