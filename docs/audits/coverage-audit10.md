## Summary

Twenty-nine new tests for offline audit reporting cover workload timing, aggregation, subprocess results and collection errors using local fixtures. The existing suite ran 55 cases. The report increased from 953 to 1170 hits on 1349 lines and 252 to 330 on 412 branches. benchmark.py hit 125 of 126 lines, run_benchmark.py 314 of 320. A controlled off-by-one mutation in the 95th percentile calculation was detected (20 ms instead of 19 ms, exit 1), then the original source was restored.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --project server --no-sync python -m coverage run --source=server/scripts/backend_audit -m unittest discover -s server/scripts/backend_audit",
      "environment": "Windows Python 3.12.13, Coverage.py 7.15.1 with COVERAGE_RCFILE=server/scripts/backend_audit/coverage.ini. 55 passed offline.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-audit10-after/backend-audit.xml"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "backend",
      "command": "ruff check server/scripts/backend_audit",
      "environment": "Windows offline, passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-audit10.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "backend",
      "command": "python -m unittest discover -s server/scripts/backend_audit",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "No live service, database, external benchmark or real account was used. Coverage reflects the existing reporting tool logic, not production throughput."
  ]
}
```
