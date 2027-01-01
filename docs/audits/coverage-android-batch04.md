# Android coverage checkpoint, batch 4

The 58 additional cases cover account isolation, navigation, delayed search
results, message actions, settings, incoming content and file sharing.
Together with [batch 3](coverage-android-batch03.md) there are 127 new JVM
tests since #451. No changes to the report denominator in this iteration.

| JaCoCo | Passed | Lines | Branches | Methods |
| --- | ---: | ---: | ---: | ---: |
| Batch 3 debug | 394 | 4165/7045 | 3362/6603 | 1091/1840 |
| Final debug | 452 | 5120/7045 | 3923/6603 | 1335/1840 |
| Batch 3 release | 394 | 4163/7023 | 3359/6577 | 1091/1840 |
| Final release | 452 | 5119/7023 | 3914/6577 | 1335/1840 |

No failures or skips. Final incremental run took 178 seconds on Windows.
A previous full run had the same line counts and two more covered branches
in debug. Independent review led to checking the notification channel's actual
importance and the entire sequence of attachment opens. The final debug
increment over batch 3 is 955 covered lines. Gains include FlintApp.kt
(282/308), FlintModel.kt (923/1232), OtherScreens.kt (437/667),
ChatScreen.kt (449/684), SharePicker.kt (105/109) and IncomingShare.kt (26/26).

[Main after #453](https://github.com/FlintChat/Flint/actions/runs/53120060823)
was cf60cd009044f4968c0220bd48f59a8937be6c5c, 60.9% overall, 62.4% line,
51.6% branch, 90.4% new code, gate OK and 20,927 missed lines, 4,323 missed
conditions. The elapsed time including waits was 15m39s. All three SHA-bound
artifacts were downloaded. The scanner read both Cobertura XMLs, JaCoCo,
Rust LCOV and C++ LLVM. Rust source coverage reached 67.1% for screenshare/src,
51.5% for update-helper, 80.5% for update-core and 75.8% for release-tool.
The subsequent Python PR changed no Android sources.

## Summary

Add 127 JVM tests for Compose navigation, account and notification isolation, transfers, session ownership, notifications, call controls and media isolation. Use test-only Robolectric and Android resources to run Compose in both variants. Collect probes for dynamically loaded classes. Keep the existing JaCoCo report scope and application manifest. Fix a reproduced index exception when opening a chat directly at an older search hit. Check the contended monitor from a single JVM snapshot in the existing 1,000-round stress test.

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
      "environment": "Windows, JDK 17 toolchain and Android SDK, 452 passed per variant, no skips",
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
    "The new tests use a Robolectric API 35 sandbox, package-manager test activity, temporary files and controlled media/network boundaries. No device, service or physical capture.",
    "The Linux job and post-merge Sonar measurements are pending at submission. The JVM coverage percentages are local, with no summation across variants."
  ]
}
```
