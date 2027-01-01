## Summary

Extract the existing per-track delivery and connection event handling without changing the public interface. Eight new tests exercise native I420 and I422 frames, padded strides, stale publication, oversized frame recovery and ordered room events. Independent review covered the event and lock semantics. Two controlled mutations allowed obsolete frame writes and continued after disconnect. Both assertions failed as intended (exit 101), then the restored RTC suite passed. Base a33b4250.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- rtc::",
      "environment": "Windows MSVC, local WebRTC buffers, 42 passed in 56.7s",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/frtc07e/rtc07final.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib -- rtc::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Two existing SFU-only cases ignored in the local run. No physical devices. Mutation receipt E:/Temp/frtc07e/rtc07mutant.json. Main coverage requires a post-merge analysis."
  ]
}
```
