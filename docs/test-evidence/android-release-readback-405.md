# Android delivery verification after PR #405

The [failed server release](https://github.com/socir9/Flint/actions/runs/52364726340) built 0.2.71, then failed the installed receiver's directory trust check before activation. The [previous run](https://github.com/socir9/Flint/actions/runs/52341447996) also failed there, and the publicly served 0.2.70 differs from that run's candidate. These observations do not establish which account owns the directory.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {"platform":"Linux","kind":"automated","area":"client","command":"gradle -p screenshare/android/kotlin --max-workers=3 :app:assembleRelease","environment":"Gradle 8.11.1, JDK 17, Android SDK 35","result":"PASS","source":"self-reported","artifact":"Local unsigned APKs for ARM64, ARMv7 and x86_64"},
    {"platform":"Linux","kind":"automated","area":"infrastructure","command":"python -m unittest discover -s .github/scripts -p test_verify_android_feed.py","environment":"Python, mocked HTTP and signer failure","result":"PASS","source":"self-reported","artifact":"5 tests including stale, missing, corrupt and replaced artifacts"},
    {"platform":"Linux","kind":"automated","area":"infrastructure","command":"python -m unittest discover -s screenshare/android/scripts -p test_transfer_update.py","environment":"Python, isolated fixtures","result":"PASS","source":"self-reported","artifact":"4 transfer tests"},
    {"platform":"Linux","kind":"automated","area":"infrastructure","command":"actionlint .github/workflows/server-android-release.yml","environment":"actionlint 1.7.7","result":"PASS","source":"self-reported","artifact":"Local workflow validation, exit 0"},
    {"platform":"Linux","kind":"manual","area":"integration","command":"1. Compare embedded_hash on the unsigned ARM64 release with client_hash on the app directory. 2. Run verify_android_feed.verify() with zero wait against the public feed and require TimeoutError for the previous release.","environment":"Python, Android SDK build tools 35.0.0, HTTPS","result":"PASS","source":"self-reported","artifact":"Local digest matched. The signed 0.2.70 release failed the new source match as expected."},
    {"platform":"Windows","kind":"automated","area":"integration","command":"Private Android signer and publication","environment":"Private release runner","result":"NOT RUN","source":"self-reported","artifact":"None","reason":"Private repository and host administration are unavailable from this checkout"}
  ],
  "limitations": ["The private release owner must confirm the automatic Android trigger and verify a production readback after deployment. The legacy receiver remains restricted. No server permissions, feed contents or signing identities were changed."]
}
```
