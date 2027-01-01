## Summary

Fourteen isolated Rust cases exercise local call signaling, supersession, stale snapshots, account invalidation, queue saturation and capture cancellation. The tests keep actual media admission closed. No microphone, camera, desktop or public network is used.

A controlled mutation changed the revision equality guard to allow a newer revision through. The stale snapshot assertion failed with exit 101. The source was restored before verification. The local focused profile includes 111 product lines previously missed by the reference line sets in backend.rs.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +stable llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --lcov --output-path E:/Temp/flint-calls10.lcov -- backend::call_lifecycle_tests:: --test-threads=1",
      "environment": "MSVC 1.98.0, local loopback. 14 passed in 0.76s.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-calls10.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare -- backend::call_lifecycle_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Local comparison uses matching source lines from 53199607034 and the subsequent events tests. Verify the net change after a full main scan."
  ]
}
```
