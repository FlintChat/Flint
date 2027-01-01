# Android coverage checkpoint, batch 5

The latest iteration adds 39 tests beyond [batch 4](coverage-android-batch04.md).
It also checks the share replacement after joining the cancelled import job,
including the unchanged draft, recipient and copied files. Media tests wait
for the actual player END state before asserting cleanup or recreating a surface.
Robolectric's player does not verify physical decoders, camera or microphone.

| Windows JaCoCo | Passed | Lines | Branches | Methods |
| --- | ---: | ---: | ---: | ---: |
| Batch 4 debug | 452 | 5120/7045 | 3923/6603 | 1335/1840 |
| Final debug | 491 | 5651/7045 | 4289/6603 | 1481/1840 |
| Batch 4 release | 452 | 5119/7023 | 3914/6577 | 1335/1840 |
| Final release | 491 | 5650/7023 | 4279/6577 | 1481/1840 |

The final incremental run took 156 seconds. No failures or skips. Debug gained
531 covered lines in this iteration. VideoPlayback.kt reached 113/125 lines,
FlintModel.kt 1074/1232 and OtherScreens.kt 607/667. Physical media integration,
some permissions, and exceptional UI paths remain outside this evidence.

The [previous Linux CI run](https://github.com/FlintChat/Flint/actions/runs/53121980084)
passed at 11f2bdf8 with 5120/7045 debug and 5119/7023 release lines in artifact
18393824787. This is the earlier batch only. The new commit needs fresh CI.

[Main after #452](https://github.com/FlintChat/Flint/actions/runs/53121829247)
at ac67d5f465df7d08abb303c41d138dcedcb2e625 reported 61.1% overall, 62.5%
line, 52.0% branch and 94.9% new code with gate OK. There were 20840 missed
lines and 4285 missed conditions, down 87 and 38 from #453. Coverage for
.github/scripts rose from 29.8% to 46.6%, scripts from 38.8% to 40.7%.

## Summary

Add 166 JVM tests for Compose navigation, account and notification isolation, transfers, session ownership, notifications, call controls and media isolation. Use test-only Robolectric and Android resources to run Compose in both variants. Collect probes for dynamically loaded classes. Keep the existing JaCoCo report scope and application manifest. Fix a reproduced index exception when opening a chat directly at an older search hit. Check the contended monitor from a single JVM snapshot in the existing 1,000-round stress test.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 :compose:app:testDebugUnitTest :compose:app:testReleaseUnitTest :compose:app:jacocoDebugUnitTestReport :compose:app:jacocoReleaseUnitTestReport",
      "environment": "Windows, JDK 17 toolchain and Android SDK, 491 passed per variant, no skips",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "screenshare/android/kotlin/app/build/reports/jacoco/{jacocoDebugUnitTestReport,jacocoReleaseUnitTestReport}/"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 :compose:app:testDebugUnitTest --tests dev.flint.ConversationScreenTest.openingAChatAtASearchHitPrioritizesThatMessageOverTheNewest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows before the scroll fix",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-ui-03red.log",
      "reason": "Expected RED before repair. Two scroll requests contended at first layout. The identical regression passes in both final suites."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "./gradlew :compose:app:testDebugUnitTest :compose:app:testReleaseUnitTest",
      "environment": "Linux CI",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "Local verification was on Windows. Await hosted jobs."
    }
  ],
  "limitations": [
    "The tests include call admission, video fallback, media release and updater errors. The new tests use a Robolectric API 35 sandbox, package-manager test activity, temporary files and controlled media/network boundaries. No device, service or physical capture.",
    "The Linux job and post-merge Sonar measurements are pending at submission. The JVM coverage percentages are local, with no summation across variants."
  ]
}
```
