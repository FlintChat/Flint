## Summary

Give the existing Android JVM test job its own primary cache key. Prefer a previous test runtime cache, with the old compile cache available for bootstrapping. Keep artifact SHA checks, permissions, production and fork boundaries, Gradle targets and CodeQL intact.

[CodeQL job](https://github.com/FlintChat/Flint/actions/jobs/164510209434) saved the compile-only key before the [JVM test job](https://github.com/FlintChat/Flint/actions/jobs/164510216086) could reserve it. Subsequent Android jobs restored that key but needed to fetch Robolectric nativeruntime-dist-compat 1.0.20. Maven Central returned 429 on both [b8829794](https://github.com/FlintChat/Flint/actions/jobs/164617877197) and [af597fbb](https://github.com/FlintChat/Flint/actions/jobs/164626476865). A regression test comparing actual workflow keys failed on the shared key and passed after the change.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest discover -s scripts/tests -p test_coverage_triggers.py",
      "environment": "Windows Python with Git Bash ahead of the unavailable WSL launcher, 8 passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android-runtime08.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/android.yml",
      "environment": "Windows actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android-runtime08.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "./gradlew --no-daemon :compose:app:assembleDebug :compose:app:testDebugUnitTest :compose:app:testReleaseUnitTest",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "No caches removed. PRs cannot seed trusted caches. A successful trusted build must populate the new key before a subsequent main run can demonstrate reuse. First-time downloads can still be rate-limited."
  ]
}
```
