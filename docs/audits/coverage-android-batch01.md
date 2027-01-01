# Android coverage checkpoint, 2027-01-01

Starting revision ab67ead2143e7923834198c5ccc4b275bfc8fa61. The SonarQube main
[analysis](https://github.com/FlintChat/Flint/actions/runs/53046300267)
reported 55.1% overall, 57.5% lines, 39.9% branches and 95.3% new code with
23,567 missed lines and 5,327 missed conditions. Gate OK. Native LLVM was
missing from the scanner arguments. This is a historical, incomplete baseline.

Local Windows JaCoCo counters, no summation across variants. The comparison
checkout already includes the first three link and microphone tests.

| JVM run | Tests passed | Lines | Branches | Methods |
| --- | ---: | ---: | ---: | ---: |
| 419f832b debug | 209 | 1793/7030 | 1613/6609 | 484/1832 |
| Batch 1 debug | 266 | 2494/7036 | 2150/6609 | 663/1831 |
| Batch 1 release | 266 | 2494/7014 | 2149/6583 | 663/1831 |

Both final variants had zero skipped and zero failed tests. The debug change
is +701 covered lines and 695 fewer missed lines relative to 419f832b.
FlintModel.kt went from 33 to 432 of 1232 lines, ChatAudio.kt from 0 to 94 of
159, and AndroidUpdater.java from 0/127 to 123/133. Test seams account for the
change in line count. The real updater still uses the platform SDK, supported
ABIs, HTTPS and the same signature checks. Three empty LruCache subclasses
were replaced by equivalent direct instances for JVM constructor interception.

## Summary

Add 60 JVM tests and four instrumentation cases for Android. Exercise history, drafts, search, sharing, links, audio playback and cancellation, unread checkpoints and retry, APK validation and the credential form. A second visible notification now acts as a deletion barrier before checking replacement alerts. No workflow or coverage scope changes.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=3 :compose:app:testDebugUnitTest :compose:app:testReleaseUnitTest :compose:app:jacocoDebugUnitTestReport :compose:app:jacocoReleaseUnitTestReport",
      "environment": "Windows, Android SDK, Gradle wrapper, 266 passed per variant",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "screenshare/android/kotlin/app/build/reports/jacoco/{jacocoDebugUnitTestReport,jacocoReleaseUnitTestReport}/"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": ".\\gradlew.bat --no-daemon --max-workers=3 -PflintLocalStack=true \"-PflintLocalApi=http://127.0.0.1:19876/api/v1/\" :compose:app:assembleDebug :compose:app:assembleDebugAndroidTest",
      "environment": "Windows, Android SDK, local API on loopback",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "screenshare/android/kotlin/app/build/outputs/apk/"
    },
    {
      "platform": "Other",
      "kind": "automated",
      "area": "integration",
      "command": "adb -s emulator-5592 shell am instrument -w -e class 'dev.flint.FlintUiTest#blankCredentialsAreRejectedBeforeAnyLoginAttempt,dev.flint.FlintUiTest#registrationRejectsShortPasswordAndClearsItOnReturnToLogin,dev.flint.FlintUiTest#pendingLoginDisablesEditsAndSessionControls,dev.flint.MessageNotifierTest,dev.flint.MessageLifecycleTest#rememberedSessionChecksUnreadAfterModelIsGone' dev.flint.kotlin.test/androidx.test.runner.AndroidJUnitRunner",
      "environment": "Android 36 headless x86_64 emulator with both debug APKs installed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-ui-b1b.log (6 passed, 39.994 seconds)"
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
      "reason": "Local JVM validation was on Windows. Await hosted Linux jobs."
    }
  ],
  "limitations": [
    "The emulator results cover only the selected six cases. They are separate from JVM coverage. No physical device or live update installation was used.",
    "Hosted CI and post-merge Sonar metrics are pending at submission."
  ]
}
```
