## Summary

Twenty-three new tests target the Android publishing tool in temporary directories, without performing a deployment. Exercise CLI validation, digest mismatches, read-only plans, lock and directory policy, stale handoffs, idempotency, immutable collisions and rollback retention. Mock the Linux-only privileged operations. On Windows the pwd import shim applies only while loading the test target.

Coverage.py measured 80 to 209 hits on 226 statements and 31 to 78 branch outcomes on 90. Four controlled mutations to temporary copies lost the candidate checksum, stable-read, collision or late compare-and-swap protection. Each failed a targeted assertion. Original implementation unchanged.

The post-sync run on 3b7bedca confirmed the same 209/226 lines and 78/90 branch outcomes with coverage.py 7.18.1. The raw local logs are not committed. All controls use disposable paths. The original isolated Linux root test is not enabled on a workstation.

Review reproduced 12 setup errors on Python 3.10 due to TestCase.enterContext, introduced in Python 3.11. The tests now register an ExitStack cleanup with TestCase.addCleanup before applying any patches. Both Python versions checked below passed after the change. The earlier hosted Sonar attempt on 512b53d7 stopped before ScreenShare completed. No partial result was accepted.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m coverage run --branch --include=screenshare/android/scripts/publish-android.py -m unittest screenshare/android/scripts/test_publish_android.py",
      "environment": "Python 3.12.13, Coverage.py 7.15.1. 33 passed, 1 existing root-only case skipped.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/.coverage-android-tools10-final.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python3 -m unittest screenshare/android/scripts/test_publish_android.py",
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
      "command": "python -m coverage run --branch --include=screenshare/android/scripts/publish-android.py -m unittest screenshare/android/scripts/test_publish_android.py",
      "environment": "Windows, isolated coverage data directory. 33 passed, 1 skipped, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android-tools10.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest screenshare/android/scripts/test_publish_android.py",
      "environment": "Python 3.10, local isolated test data, 33 passed, 1 existing root-only case skipped, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android-tools10.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest screenshare/android/scripts/test_publish_android.py",
      "environment": "Python 3.12, local isolated test data, 33 passed, 1 existing root-only case skipped, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android-tools10.md"
    }
  ],
  "limitations": [
    "Offline policy tests do not establish that a real publication or privileged update would succeed. No release or service interaction was attempted."
  ]
}
```
