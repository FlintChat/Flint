## Summary

Run four existing Linux audio cases using fresh PulseAudio daemons and private sockets on the disposable hosted runner. Load only null sinks and synthetic sources without opening host audio. Confirm active private generators before and after the filtering test. Require a stop request for the enumeration failure case. Append exact named runs to the same stable LLVM profiles and export LCOV once. Independent review covered sink ownership, environment isolation and child cleanup.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "python -m unittest discover -s screenshare/tests/support -p test_run_local_pulse.py",
      "environment": "Windows, Python. Nine runner tests passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-pulse08.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/screenshare.yml",
      "environment": "Windows, actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-pulse08.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_pulse.py --coverage",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Local harness tests check isolation and control flow. Live null sinks and filtering require the Linux CI job. No desktop sound server used."
  ]
}
```
