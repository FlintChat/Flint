## Summary

Twenty-nine new tests for offline audit reporting cover workload timing, aggregation, subprocess results and collection errors using local fixtures. The existing suite ran 55 cases. The report increased from 953 to 1170 hits on 1349 lines and 252 to 330 on 412 branches. benchmark.py hit 125 of 126 lines, run_benchmark.py 314 of 320. A controlled off-by-one mutation in the 95th percentile calculation was detected (20 ms instead of 19 ms, exit 1), then the original source was restored.

On c5b9cb0e the repeated Windows suite exited 0 and Ruff exited 0. Expected rejection messages in the tests belong to negative fixtures. No raw process logs are included in Git.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --offline --project server --no-sync python -m coverage run --source=server/scripts/backend_audit -m unittest discover -s server/scripts/backend_audit",
      "environment": "Windows Python 3.12.13, Coverage.py 7.15.1, COVERAGE_RCFILE=server/scripts/backend_audit/coverage.ini. Verified on c5b9cb0e, 55 passed in 7.082s, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-audit10-after/backend-audit.xml"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --offline --project server --no-sync ruff check server/scripts/backend_audit",
      "environment": "Windows offline on c5b9cb0e, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-audit10.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --project server --no-sync python -m coverage run --source=server/scripts/backend_audit -m unittest discover -s server/scripts/backend_audit",
      "environment": "Ubuntu 24.04 from repository root on e63c6d09, COVERAGE_RCFILE=${GITHUB_WORKSPACE}/server/scripts/backend_audit/coverage.ini and COVERAGE_FILE=${RUNNER_TEMP}/backend-audit.coverage. 55 passed in 2.412s, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53213140010/job/164786410374"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --project server --no-sync python -m coverage combine",
      "environment": "Ubuntu 24.04 from repository root on e63c6d09, COVERAGE_RCFILE=${GITHUB_WORKSPACE}/server/scripts/backend_audit/coverage.ini and COVERAGE_FILE=${RUNNER_TEMP}/backend-audit.coverage. Exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53213140010/job/164786410374"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "backend",
      "command": "uv run --project server --no-sync python -m coverage xml --omit='*/test_*.py' -o \"${RUNNER_TEMP}/orbitchat-backend-reports/backend-audit.xml\"",
      "environment": "Ubuntu 24.04 from repository root on e63c6d09, COVERAGE_RCFILE=${GITHUB_WORKSPACE}/server/scripts/backend_audit/coverage.ini and COVERAGE_FILE=${RUNNER_TEMP}/backend-audit.coverage. Exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53213140010/job/164786410374"
    }
  ],
  "limitations": [
    "No live service, database, external benchmark or real account was used. Coverage reflects the existing reporting tool logic, not production throughput."
  ]
}
```
