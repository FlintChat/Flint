# Rust coverage checkpoint, batch 2

Twelve RTC, ten transfer and eight recovery tests. A fresh target directory
confirmed source attribution after an earlier focused LCOV report contained
dependency paths from more than one checkout. Local reports are for diagnosis
only. CI must generate new reports from the PR head.

Whole workspace comparison from Windows, stable 1.98.0. The final run below
also includes login, updates and profile tests from batch 3.

| File | Earlier covered / total | Combined at 9344e9a5 |
| --- | ---: | ---: |
| backend.rs | 3559/4649 | 3778/4649 |
| rtc.rs | 237/1747 | 306/1779 |
| update-core/src/install.rs | 1017/1340 | 1102/1340 |

Changes to private helpers in rtc.rs increased the denominator by 32.
A focused run exercised 33 RTC tests. The two LiveKit cases remain gated by
their existing external fixture requirement. The install suite checked schema,
nonce, version, PID and update trust identity, including negative variants.

## Summary

Verify recovery and session boundaries with temporary installation trees, local HTTP responses, channel deadlines and consent changes. The additional HTTP assertions check the preserved remote cache as well as the visible row.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p orbitchat-update-core --test install",
      "environment": "Windows, Rust 1.98.0, local disposable trees",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-install-check-r2.log (30 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --features synthetic-media-tests -- backend::transfer_tests",
      "environment": "Windows, Rust 1.98.0, isolated loopback",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-transfer02.log (10 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare -p orbitchat-update-core --lib --test install --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rtc-install-b2.lcov -- --test-threads=1",
      "environment": "Windows, real Rust library, isolated target",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-rtc-install-b2.lcov (194 passed, eight pre-existing ignored)"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml --workspace",
      "environment": "Linux CI",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "Local verification was on Windows. Await hosted jobs."
    }
  ],
  "limitations": [
    "No live room, system install or device capture. The focused run covers only selected targets. See the combined workspace report for the full rerun."
  ]
}
```
