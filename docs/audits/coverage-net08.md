## Summary

Fourteen isolated Rust client tests cover streaming and declared size limits, partial responses, timeout and permit reuse, upload reservation identity, invalidated sessions, storage failures and safe error messages. Controlled mutation allowed one excess byte. The four-byte response on a three-byte limit produced an assertion failure (exit 101). After restoring the original guard all cases passed. The focused Windows run hit 154 lines missed in the Linux report for 53162949178 within matching executable line sets in network/api.rs.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +stable llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib --lcov --output-path E:/Temp/flint-net08.lcov -- network::api::recovery_tests:: --test-threads=1",
      "environment": "Windows MSVC 1.98.0 loopback. 14 passed in 1.64s.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-net08.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib -- network::api::recovery_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Local loopback and controlled clocks only. Cross-platform comparison does not imply a main coverage gain."
  ]
}
```
