# Android coverage checkpoint, batch 3

Baseline [#451](https://github.com/FlintChat/Flint/pull/451), main
`f8571fa5894e8776b05df6075143fef93612e586`. The [main scan](https://github.com/FlintChat/Flint/actions/runs/53074060650)
took 16m28s including producer waits. SonarQube MCP and REST reported 58.6%
overall, 59.7% line, 51.6% branch, 90.1% new code, gate OK, 22378/55561
missed lines and 4323/8927 missed conditions. Relative to #450 this was +3.2
percentage points overall and 1029 fewer missed lines. Android increased from
24.8% to 39.8%. ScreenShare/src was 64.3%, update-helper 38.3%, update-core
72.5%, release-tool 62.0%, server 79.5%, deploy 50.8%. The C++ file retained
15/16 lines, with 5/8 conditions in this run. Rust branch data unavailable.

[Android main run](https://github.com/FlintChat/Flint/actions/runs/53074060669)
artifact 18375395933 matched the SHA above and both local line counts. CI
recorded one extra branch in each variant. Both Cobertura reports, the two
JaCoCo reports, Rust LCOV and C++ LLVM were included. CFamily used AutoConfig.

## New local measurements

| Stage | Passed | Lines | Branches | Methods |
| --- | ---: | ---: | ---: | ---: |
| Previous debug | 325 | 2828/7044 | 2617/6603 | 729/1840 |
| New debug | 394 | 4165/7045 | 3362/6603 | 1091/1840 |
| Previous release | 325 | 2827/7022 | 2614/6577 | 729/1840 |
| New release | 394 | 4163/7023 | 3359/6577 | 1091/1840 |

The final incremental run took 107 seconds. Debug gained 1337 covered lines.
Credentials.kt covers 156/156, ChatPages.kt 222/241, FlintModel.kt 789/1232,
ChatScreen.kt 337/684 and OtherScreens.kt 263/667. Rendering and platform
integration paths remain significant gaps.

## Reproductions

* The first standalone login UI test passed with no JaCoCo hits. Enabling
  [no-location class instrumentation](https://www.jacoco.org/jacoco/trunk/doc/agent.html)
  recovered real probes, excluding only dynamic JDK internals from agent instrumentation.
* Release did not expose the debug Compose host. Registering the activity with
  the test sandbox package manager keeps it out of the release manifest.
* A color dialog could fail to idle with forced screen dimensions. Using default
  dimensions fixed the [Robolectric problem](https://github.com/robolectric/robolectric/issues/8460).
* A search target present at first render caused IndexOutOfBoundsException in
  AwaitFirstLayoutModifier. An explicit jump now wins over follow-newest. Tests
  cover initial, delayed and already-open conversation jumps.
* The concurrency probe could read BLOCKED and then encounter a null lock in a
  later sample. It now requires both the state and expected lock identity in
  the same sample, keeping the deadline and all 1000 interleavings.

## Summary

Add 69 JVM tests for Compose, transfers, session ownership, notifications, call controls and media isolation. Use test-only Robolectric and Android resources to run Compose in both variants. Collect probes for dynamically loaded classes. Keep the existing JaCoCo report scope and application manifest. Fix a reproduced index exception when opening a chat directly at an older search hit. Check the contended monitor from a single JVM snapshot in the existing 1,000-round stress test.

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
      "environment": "Windows, JDK 17 toolchain and Android SDK, 394 passed per variant, no skips",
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
