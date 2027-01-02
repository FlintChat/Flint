## Summary

Extend the existing exact-filter Linux SFU session without starting another server or opening devices. Exercise no-microphone refusal, independent incoming audio preferences, sender mute and repeated mute, continued screen audio, resumed voice and rejected late actions after duplicate cancellation. Require fresh decoded frames after toggles. Keep the existing frame replacement and FFmpeg teardown assertions. No additional ignored test definition or production change.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --test synthetic_session --no-run",
      "environment": "MSVC 1.98.0. Compilation exit 0 before and after the assertion review. Final compile 5.70s.",
      "source": "self-reported",
      "result": "PASS",
      "artifact": "docs/audits/coverage-rtc11.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_sfu.py --coverage",
      "environment": "GitHub Actions disposable Linux CPU runner",
      "source": "self-reported",
      "result": "NOT RUN",
      "reason": "The local environment is Windows. See the attached hosted checks for the actual Linux operation.",
      "artifact": "none before PR creation"
    }
  ],
  "limitations": [
    "Windows compilation is not a network or transport test. Local receipt E:/Temp/flint-rtc11-review-evidence/rtc11review.json is not included in Git."
  ]
}
```
