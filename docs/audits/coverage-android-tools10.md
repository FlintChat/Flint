## Summary

Twenty-three new tests target the Android publishing tool in temporary directories, without performing a deployment. Exercise CLI validation, digest mismatches, read-only plans, lock and directory policy, stale handoffs, idempotency, immutable collisions and rollback retention. Mock the Linux-only privileged operations. On Windows the pwd import shim applies only while loading the test target.

Coverage.py measured 80 to 209 hits on 226 statements and 31 to 78 branch outcomes on 90. Four controlled mutations to temporary copies lost the candidate checksum, stable-read, collision or late compare-and-swap protection. Each failed a targeted assertion. Original implementation unchanged.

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
    }
  ],
  "limitations": [
    "Offline policy tests do not establish that a real publication or privileged update would succeed. No release or service interaction was attempted."
  ]
}
```
