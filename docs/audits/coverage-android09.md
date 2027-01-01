## Summary

Thirteen deterministic JVM cases exercise permission denial and late callbacks, timeout, projection failure, routing, reconnect and media state in RealtimeBridge. A controlled isolated class mutation extending the connection timeout from 60 to 61 seconds failed the time boundary assertion with exit 1. The original source was never modified. The restored suite passed 13/13 offline.

The focused JaCoCo report recorded 522/832 lines and 406/1054 branches for RealtimeBridge.kt, including 64 lines missed in the older local batch06 baseline. Counts describe one debug filter only.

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
    }
  ],
  "limitations": [
    "JVM tests isolate SDK boundaries. They do not prove physical device or live Android SFU behavior. E:/Temp/flint-android09/mutant.xml records the negative control."
  ]
}
```
