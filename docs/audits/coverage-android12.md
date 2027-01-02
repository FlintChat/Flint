## Summary

Twenty new Compose tests exercise recording lifecycle, abandonment and pause, attachment picking, swipe reply, pagination, photo gestures, damaged images, permission handling and settings navigation with controlled Android services. No host microphone, system settings or external publication. The first settings fixture lacked a matching handler. Registering explicit intent filters corrected the fixture before measurement.

Against the matching debug report at 073ac158 (artifact 18459789983), the focused run hit 73 previously missed ChatScreen.kt lines and 38 OtherScreens.kt lines. Positive differences in covered conditions per line were at least 32 and 24 respectively. These counts are local comparisons. CI never combines reports from distinct revisions.

Independent review added an explicit retry of the microphone test, with two distinct read cycles on the private Robolectric source. An initial assertion did not pump Compose before observing the counter and timed out. The final test waits on visible state and verifies the counts as well as no new permission prompt.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 --console=plain --offline :compose:app:testDebugUnitTest --tests dev.flint.*ScreenInteractionTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows Robolectric, restored classes, 20 passed, 0 skipped in 51.76s, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android12.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 --console=plain --offline -I E:/Temp/flint-android12/mutation.gradle :compose:app:testDebugUnitTest --tests dev.flint.*ScreenInteractionTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows, controlled isolated compiled class copies, exit 1.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android12.md",
      "reason": "Four assertions detected the three changes to double-tap zoom 2.5 to 2.0, video versus audio selection and the notification channel identifier. No changes to the production source. Clean run passed after removing the init script."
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
      "reason": "The local environment is Windows. See the attached hosted checks for Linux execution."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": ".\\gradlew.bat --no-daemon --max-workers=2 --console=plain --offline :compose:app:testDebugUnitTest --tests dev.flint.SettingsScreenInteractionTest :compose:app:jacocoDebugUnitTestReport",
      "environment": "Windows Robolectric, 9 passed after review, no skips, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-android12.md"
    }
  ],
  "limitations": [
    "No physical Android hardware, camera or live session used. Local logs and mutation data are not included in Git."
  ]
}
```
