## Summary

Fourteen desktop Rust client tests exercise real local HTTP and temporary caches, multipart image resizing, checksum failures and cleanup, profile edits, stale session rejection, failed login and registration rollback. Review moved the tests under the existing test tree to keep test code separate from application counters.

The final focused Windows run hit 420 product lines in backend.rs, including 167 missed by the earlier local batch05 report. No production line hits were lost in the move. A controlled mutation swapping banner and avatar patch fields failed the upload assertion with exit 101. After restore, all 14 cases passed with no ignored cases.

CodeRabbit identified a schedule where early cancellation could hide a missing post-lock guard. Both tasks now signal that they passed their initial cancellation checks before the write gate opens. Removing just the stale-intent guard after the lock produced two PATCH calls instead of one and failed the assertion (exit 101). After restoration the 14 profile tests passed.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +stable llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --lcov --output-path E:/Temp/flint-profile07-final.lcov -- backend::profile_flow_tests:: --test-threads=1",
      "environment": "Windows MSVC 1.98.0, loopback and temporary files. 14 passed in 2.14s after build",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-profile07-final.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare -- backend::profile_flow_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare -- backend::profile_flow_tests:: --test-threads=1",
      "environment": "Windows MSVC after queued profile synchronization, 14 passed in 1.62s.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-rust-batch07.md"
    }
  ],
  "limitations": [
    "Comparative Windows LCOV is not a full main scan. The shared Android target lacks the desktop test HTTP dependencies. No external network or real user session."
  ]
}
```
