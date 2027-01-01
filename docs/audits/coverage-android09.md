## Summary

Thirteen deterministic JVM cases exercise permission denial and late callbacks, timeout, projection failure, routing, reconnect and media state in RealtimeBridge. A controlled isolated class mutation extending the connection timeout from 60 to 61 seconds failed the time boundary assertion with exit 1. The original source was never modified. The restored suite passed 13/13 offline.

The focused JaCoCo report recorded 522/832 lines and 406/1054 branches for RealtimeBridge.kt, including 64 lines missed in the older local batch06 baseline. Counts describe one debug filter only.

Review strengthened the late permission grant and projection attempt checks. The restored offline run passed 13 tests again. [Main Android 164670210280](https://github.com/FlintChat/Flint/actions/jobs/164670210280) restored Gradle modules but failed 19 Robolectric classes in MavenArtifactFetcher. A separate cache now holds only the instrumented Android SDK. Only successful main pushes and main dispatches can save it, after both JVM variants and JaCoCo. Validate restored JARs against the accompanying SHA-512 sidecar before tests. This detects partial transfers, it does not independently authenticate the SDK publisher. No repository mirror, credential, privilege or exclusion changes.

CodeRabbit follow-up covers the actual cache-save expression with 36 event, ref and hit combinations. The checker uses only literal comparisons and boolean operators. An in-memory mutation allowing the integration branch failed four negative cases and left the checkout unchanged.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 --console=plain --offline :compose:app:testDebugUnitTest --tests dev.flint.RealtimeBridgeRecoveryTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows, offline Gradle, 13 passed with no skips.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-android09/restored.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "./gradlew --no-daemon :compose:app:testDebugUnitTest :compose:app:testReleaseUnitTest",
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
      "command": "python -m unittest discover -s scripts/tests -p test_coverage_triggers.py",
      "environment": "Windows with Git Bash, 11 passed. Includes corrupt and missing SDK checksum checks and 36 save-policy cases.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android09.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/android.yml",
      "environment": "Windows actionlint 1.7.12. Also ran the integrity step against the local SDK cache.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android09.md"
    }
  ],
  "limitations": [
    "JVM tests isolate SDK boundaries. They do not prove physical device or live Android SFU behavior. E:/Temp/flint-android09/mutant.xml records the negative control.",
    "A cold cache still requires Maven. The original MavenArtifactFetcher exception does not specify the HTTP response code. Hosted cache reuse requires a successful seed on main."
  ]
}
```
