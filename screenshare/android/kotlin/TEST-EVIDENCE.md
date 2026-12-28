# Flint client verification

## Android 0.2.32

The attachment button, message field, and microphone or send button share a vertical center. Screen sharing requests 60 FPS and ignores obsolete frame-rate preferences. The camera keeps its existing 30 FPS configuration.

On Windows with Gradle 8.11.1, JDK 17, and Android SDK 35, `:app:testDebugUnitTest` passed 36 tests. On an isolated Android API 36 x86_64 emulator the following instrumentation command passed all three tests after the fix. Each test failed against the previous client code.

```sh
adb -s emulator-5564 shell am instrument -w -r -e class dev.flint.FlintUiTest#composerControlsStayCenteredWithAccessibleTouchTargets,dev.flint.FlintUiTest#screenSharingDisplaysOnly60Fps,dev.flint.LegacyPreferencesTest dev.flint.kotlin.test/androidx.test.runner.AndroidJUnitRunner
```

The emulator used a debug APK with local endpoints. Physical devices, delivered frame rate and Linux desktop were outside the local test scope.

## Earlier verification

The Kotlin client builds from `screenshare/android/kotlin` with JDK 17, Android SDK 35, build tools 35.0.0, and Gradle 8.11.1. The debug build uses Android application ID `dev.flint.kotlin`.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "gradle -p screenshare/android/kotlin --offline --no-daemon --max-workers=3 :app:testDebugUnitTest :app:assembleDebug :app:assembleDebugAndroidTest",
      "environment": "Linux, Gradle 8.11.1, JDK 17, Android SDK 35",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "Local Gradle unit-test XML and debug APK outputs. Ten unit tests passed."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "adb -s emulator-5572 install -r -g screenshare/android/kotlin/app/build/outputs/apk/debug/app-x86_64-debug.apk && adb -s emulator-5572 install -r -t screenshare/android/kotlin/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk && adb -s emulator-5572 shell am instrument -w -r dev.flint.kotlin.test/androidx.test.runner.AndroidJUnitRunner",
      "environment": "Headless Android API 35 x86_64 emulator with host audio disabled",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "AndroidJUnitRunner output: OK (17 tests). Checks include streamed video playback, inline audio controls, playable WAV recording, history pull-to-load, the growing composer, and shared-media layout."
    },
    {
      "platform": "Linux",
      "kind": "manual",
      "area": "client",
      "command": "1. Install the ARM64 debug APK with adb install -r. 2. Launch FlintActivity with adb shell am start -W. 3. Verify that Android reports a successful package update and launch.",
      "environment": "USB-connected Vivo ARM64 Android phone",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "ADB reported Success for installation and Status: ok for the cold launch."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "gradle -p screenshare/android/platform --offline --no-daemon --max-workers=2 :app:compileReleaseJavaWithJavac",
      "environment": "Previous integration baseline, Linux, Gradle 8.11.1, JDK 17, Android SDK 35",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "Local Gradle output: BUILD SUCCESSFUL."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.100.1 rustc --offline --locked --manifest-path screenshare/android/Cargo.toml --target aarch64-linux-android --release --lib -- -C link-arg=-Wl,-z,max-page-size=16384",
      "environment": "Previous integration baseline, Linux, Rust 1.100.1, Android SDK 35, NDK 27.2.12479018",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "Local ARM64 libflint_android.so."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo test --offline --locked --manifest-path screenshare/Cargo.toml --test chat-history-scroll",
      "environment": "Linux, Rust 1.100.1, headless Slint software renderer",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "Four Rust integration tests passed. The audio layout test checks the compact height before and after the attachment is available."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "Windows client build and tests",
      "environment": "No Windows runner used",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none",
      "reason": "Verification ran on Linux and Android."
    }
  ],
  "limitations": [
    "The first streaming build failed at compilation because its cancellation callback could receive a null call. The corrected build and tests passed.",
    "The phone check verified installation and launch. Video rendering and WAV recording used synthetic emulator media, and upload and download contracts used a test server.",
    "The first desktop layout check failed because its viewport allowance excluded the measured compact height. The corrected threshold and the full chat-history test suite passed.",
    "These are local results. Hosted CI and signed release packaging are outside this evidence."
  ]
}
```

## Test Evidence

Android launcher accents and system theming on base `185e9f7`.

```json
{
  "version": 1,
  "tests": [
    {"platform":"Linux","kind":"automated","area":"client","command":"bash /tmp/flint-icon-test/tests.sh","environment":"Kotlin JVM, JUnit 4.13.2, cached Android classes","result":"PASS","source":"self-reported","artifact":"LauncherIconTest.kt, 2 tests passed"},
    {"platform":"Linux","kind":"automated","area":"client","command":"python /tmp/flint-icon-test/preview.py","environment":"Python XML checks","result":"PASS","source":"self-reported","artifact":"Six launcher aliases, desktop outline and share target verified"},
    {"platform":"Linux","kind":"automated","area":"client","command":"bash /tmp/flint-icon-test/link.sh","environment":"AAPT2 with local framework resources and a temporary focused manifest","result":"PASS","source":"self-reported","artifact":"Local icon resource package"},
    {"platform":"Linux","kind":"automated","area":"client","command":"bash /tmp/flint-icon-test/compile.sh","environment":"Local Kotlin compiler with cached dependencies, generated R and temporary BuildConfig","result":"PASS","source":"self-reported","artifact":"Local flint.jar"},
    {"platform":"Linux","kind":"automated","area":"integration","command":"./gradlew --offline :compose:app:testDebugUnitTest --tests dev.flint.LauncherIconTest","environment":"Linux x86_64","result":"FAIL","source":"self-reported","artifact":"No Gradle test result","reason":"Wrapper distribution absent and network download blocked"},
    {"platform":"Windows","kind":"automated","area":"client","command":"gradlew.bat :compose:app:testDebugUnitTest --tests dev.flint.LauncherIconTest","environment":"Windows","result":"NOT RUN","source":"self-reported","artifact":"None","reason":"Linux environment only"}
  ],
  "limitations": ["The local framework could not link remoteMessaging. The focused resource check omitted that service from a temporary manifest. Earlier standalone compilation attempts lacked WebRTC and Java sources, included in the successful run.", "Local test scripts are temporary. CI, full APK build and on-device launcher checks were not run."]
}
```

## Release note

PR #399 Android themed launcher icon changes are included in this main revision and are being published in the next Android artifact.

Release source reference: merged PR #399.

Release evidence format validated in PR description.

Release evidence area classification: Android client.

## Test Evidence

Dark launcher backgrounds following #399, based on `e1303f2`.

```json
{
  "version": 1,
  "tests": [
    {"platform":"Linux","kind":"automated","area":"client","command":"gradle -p screenshare/android/kotlin --offline --max-workers=3 :app:testDebugUnitTest --tests dev.flint.LauncherIconTest :app:assembleDebug","environment":"Gradle 8.11.1, JDK 17, Android SDK 35","result":"FAIL","source":"self-reported","artifact":"No offline APK","reason":"AndroidX fragment 1.5.4 was missing from the offline cache. Retried online."},
    {"platform":"Linux","kind":"automated","area":"client","command":"gradle -p screenshare/android/kotlin --max-workers=3 :app:testDebugUnitTest --tests dev.flint.LauncherIconTest :app:assembleDebug","environment":"Gradle 8.11.1, JDK 17, Android SDK 35","result":"PASS","source":"self-reported","artifact":"app/build/test-results/testDebugUnitTest/TEST-dev.flint.LauncherIconTest.xml, 2 tests passed. Three debug APKs built."},
    {"platform":"Linux","kind":"automated","area":"integration","command":"python .github/scripts/check_android_apks.py","environment":"Android build tools 35.0.0","result":"PASS","source":"self-reported","artifact":"screenshare/android/kotlin/app/build/outputs/apk/debug, arm64-v8a, armeabi-v7a and x86_64"},
    {"platform":"Linux","kind":"automated","area":"client","command":"python /tmp/flint-dark-icon/verify.py","environment":"Local AAPT2 resource and manifest inspection","result":"PASS","source":"self-reported","artifact":"All three APKs contain six explicit dark aliases with #282828 backgrounds, monochrome layers and the orange variant with stroke #D18A60."},
    {"platform":"Windows","kind":"automated","area":"client","command":"gradle -p screenshare/android/kotlin :app:testDebugUnitTest --tests dev.flint.LauncherIconTest","environment":"Windows","result":"NOT RUN","source":"self-reported","artifact":"None","reason":"Linux environment only"}
  ],
  "limitations": ["The local APK inspection script is temporary. Device-specific launcher caching, icon packs and rendering have not been tested on the reporting phone. No production build or publication."]
}
```

Release request: publish current Android main after merged launcher update PR #405.
