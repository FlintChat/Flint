## Summary

Two scanners ended discovery before a successful ScreenShare run had finished. See [main attempt 1](https://github.com/FlintChat/Flint/actions/runs/53270631252/attempts/1) and [PR 479](https://github.com/FlintChat/Flint/actions/runs/53270658462). Neither published incomplete coverage. The logs do not preserve the transient API response. Local regression cases reproduce both premature completion and fallback to older output when a known producer vanishes from the listing.

Keep a high-water mark for each required run and attempt, wait through incomplete snapshots and delayed artifact visibility and write the complete output set once. Unchanged PR producers stay optional. The existing overall deadline is unchanged. An incomplete required set fails the CLI. Keep valid artifacts from an earlier successful job within the same run and exact revision. An artifact from a newer attempt cannot establish producer success.

Fifteen new regression cases. The new creation-order test verifies that rerunning the earlier successful run 30 cannot displace pending run 31. An in-memory mutation preferring run_started_at selected 30 and failed the assertion. On the live GitHub API the updated resolver returned the exact runs for 8d0d41ce after all had completed. Backend 53270631225, Android 53270631246, ScreenShare 53270631254. Those match the verified Sonar retry. No secret values or raw logs are retained in Git.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "area": "infrastructure",
      "kind": "automated",
      "command": "python -m coverage run --branch --source=.github/scripts,scripts -m unittest discover -s scripts/tests -p test_resolve_sonar_coverage.py",
      "environment": "Windows, coverage.py 7.18.1, 23 passed, exit 0. 133/135 statements and 50/52 branches.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-resolver11.md"
    },
    {
      "platform": "Windows",
      "area": "infrastructure",
      "kind": "automated",
      "command": "python -m unittest discover -s scripts/tests -p 'test_sonar_*.py'",
      "environment": "Windows, Git Bash. 34 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-resolver11.md"
    },
    {
      "platform": "Windows",
      "area": "infrastructure",
      "kind": "automated",
      "command": "python -m unittest discover -s scripts/tests -p test_coverage_triggers.py",
      "environment": "Windows, Git Bash. 11 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-resolver11.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python3 -m unittest discover -s scripts/tests -p test_resolve_sonar_coverage.py",
      "environment": "Ubuntu 24.04 GitHub Actions",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "See the attached PR check for the hosted run."
    }
  ],
  "limitations": [
    "Only a full main run checks all producers end to end. No increase to job timeouts or permissions."
  ]
}
```
