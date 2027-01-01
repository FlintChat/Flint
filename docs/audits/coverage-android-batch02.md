# Android coverage checkpoint, second local iteration

Base bd2a15dcd76f545e68d087200b261d3d711aae77. This consolidates the earlier
unread-alert evidence referenced by 821215db in [batch 1](coverage-android-batch01.md).
The emulator test observed the removal of an independent control alert before
checking that a newer message in the original conversation survived.

Added 59 JVM cases after batch 1, 119 JVM and four instrumentation cases in the PR.
The same JVM tests are executed for both variants. No skipped or failed JVM cases.
Wall time for the final incremental Gradle invocation was 93 seconds.

| Local JaCoCo | Lines | Branches | Methods |
| --- | ---: | ---: | ---: |
| Batch 1 debug | 2494/7036 | 2150/6609 | 663/1831 |
| Integrated debug | 2828/7044 | 2617/6603 | 729/1840 |
| Integrated release | 2827/7022 | 2614/6577 | 729/1840 |

Debug has 334 more covered lines and 326 fewer missed lines since batch 1.
FlintModel.kt now covers 642/1232 lines and 619/1576 branches. VoiceRecording.kt
covers 38/62 lines with a real temporary file, partial-write cancellation,
rejection cleanup and a two-minute cap. The test originally relied on a desktop
sound API unavailable to this Android build. The replacement compares a complete
PCM fixture byte for byte. Coroutine error checks compare type and message
because stack trace recovery may create a new exception instance.

This measures neither physical microphone capture nor all Compose rendering.
ChatScreen.kt and OtherScreens.kt still have 672 and 653 missed lines respectively.
See the post-merge dashboard for project-wide results.

## Summary

Add 119 JVM tests and four instrumentation cases for Android. Exercise history, drafts, search, sharing, links, audio playback and cancellation, unread checkpoints and retry, APK validation and the credential form. Cover session recovery, realtime updates, legacy preferences, composer and profile decisions, and PCM staging through an injectable input. Validate exact WAV bytes against an independent Python wave reference. A second visible notification now acts as a deletion barrier before checking replacement alerts. No workflow or coverage scope changes.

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
      "environment": "Windows, Android SDK, Gradle wrapper, 325 passed per variant",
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
      "environment": "Batch 1, Android 36 headless x86_64 emulator with both debug APKs installed",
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
    "The emulator results predate the second JVM batch and cover only the selected six cases. They are separate from JVM coverage. No physical device or live update installation was used.",
    "Hosted CI and post-merge Sonar metrics are pending at submission."
  ]
}
```
