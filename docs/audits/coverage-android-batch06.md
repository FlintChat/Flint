# Android coverage checkpoint, batch 6

[Main after #454](https://github.com/FlintChat/Flint/actions/runs/53125519413),
bdfb9ae2f51d6aee2925eb8766dcd13a7446fb9b. REST and MCP agreed on 68.1% overall,
67.6% line, 70.9% branch, 96.6% new code, gate OK. Compared to #452 the project
had 2820 fewer missed lines and 1689 fewer missed conditions. Remaining totals
were 18020/55608 lines and 2596/8927 conditions. The scan took 18m31s.

[Android CI](https://github.com/FlintChat/Flint/actions/runs/53125519249)
artifact 18395927740 matched this revision with 5651/7045 debug and 5650/7023
release lines. Backend 18395933137 and ScreenShare 18396651328 matched as well.
Android reached 72.7% combined, screenshare/src 67.1%, update-core 80.5%,
update-helper 51.5%, release-tool 75.8%, server 79.5% and deploy 50.8%.
The 65% overall threshold was reached. The next is 75%.

## Local change

| JaCoCo | Tests | Lines | Branches | Methods |
| --- | ---: | ---: | ---: | ---: |
| Previous debug | 491 | 5651/7045 | 4289/6603 | 1481/1840 |
| New debug | 542 | 5996/7049 | 4534/6603 | 1568/1841 |
| Previous release | 491 | 5650/7023 | 4279/6577 | 1481/1840 |
| New release | 542 | 5995/7027 | 4520/6577 | 1568/1841 |

The final local incremental Gradle run took 187 seconds. Debug gained 345
covered lines, including transfer recovery, received media and frame dispatch.
OrbitApi.kt reached 419/436 lines, ChatAudio.kt 143/159, ChatScreen.kt 599/684
and AndroidVideoEngine.kt 99/107. Both variants have zero skipped tests.

The original worker assignment used an expression that only completed after
surface initialization. On failure it lost the context. The regression first
observed zero releases. The fixed path retains the context immediately and
the final assertion checks one release per worker. No camera, microphone,
screen share, live backend or real EGL surface was used.

An early exploratory PNG test failed in the default Robolectric decoder.
A separate independent PNG fixture exercised the actual scaling, center crop,
WebP rejection and corrupt-file fallback with native graphics. This does not
verify a physical Android device.

## Review follow-up

After the initial [Android CI run](https://github.com/FlintChat/Flint/actions/runs/53129197816)
passed on d559acad, review identified that the denial test should also observe
the recording call itself. The test now explicitly verifies zero recordVoice
calls. All 17 conversation-media tests passed per variant with the assertion.
The earlier hosted artifact 18396734270 had 5996/7049 debug and 5995/7027
release lines. Its coverage is not attributed to the follow-up revision.

## Summary

Retain the EGL worker context before initializing the surface. If initialization fails, normal shutdown can now release the context. Add 51 JVM cases for lifecycle and permission handling, local HTTP transfers, video dispatch, inline playback, image decoding and failure recovery. Preserve platform factory defaults. No workflow changes.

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
      "environment": "Windows, JDK 17 toolchain and Robolectric API 35. All 542 passed per variant.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "screenshare/android/kotlin/app/build/reports/jacoco/{jacocoDebugUnitTestReport,jacocoReleaseUnitTestReport}/"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 :compose:app:testDebugUnitTest --tests dev.flint.ConversationMediaTest :compose:app:testReleaseUnitTest --tests dev.flint.ConversationMediaTest",
      "environment": "Windows, Robolectric API 35, after the review assertion",
      "source": "self-reported",
      "result": "PASS",
      "artifact": "17 tests per variant, E:/Temp/flint-456-review.log"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 :compose:app:testDebugUnitTest --tests dev.flint.VideoFrameDispatchTest.initialMakeCurrentFailureDoesNotLeakEitherWorkerContext --tests dev.flint.PhotoPreviewTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows before the fix",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-frame06red.log",
      "reason": "Expected regression before fixing ownership. Zero worker releases were observed instead of two. Both PNG cases passed. The final regression verifies each worker separately."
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
    "Controlled EGL boundaries test dispatch and lifetime, not a physical GPU. ImageDecoder uses Robolectric native graphics. Network traffic is limited to loopback.",
    "Final CI and main coverage require the new revision."
  ]
}
```
