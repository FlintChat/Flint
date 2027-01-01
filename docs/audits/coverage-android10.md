## Summary

Twenty-one JVM cases exercise FlintModel session boundaries, pending notification navigation, permission failures, typing throttles, replay handling, private attachments and preference changes. The focused report hit 107 lines not covered in the earlier full local JaCoCo report. The per-line increase in covered branch counters was at least 109. Do not mix the local report with a different SHA in CI.

Two controlled mutations applied to an isolated class copy moved the 3000 ms typing threshold and the 32 MiB preview cap. Both failed the expected assertions. The restored run passed 21/21. An initial test fixture returned Unit instead of the downloaded path and was corrected before measurement.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 --console=plain --offline :compose:app:testDebugUnitTest --tests dev.flint.FlintModelRecoveryTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows Robolectric API 35. 21 passed offline in 31s after restore.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-android10/restored.log"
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
    "No external requests or physical Android sessions. Negative control in E:/Temp/flint-android10/mutant.xml. No percentages from multiple variants added together."
  ]
}
```
