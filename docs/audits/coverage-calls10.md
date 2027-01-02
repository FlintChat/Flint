## Summary

Fourteen isolated Rust cases exercise local call signaling, supersession, stale snapshots, account invalidation, queue saturation and capture cancellation. The tests keep actual media admission closed. No microphone, camera, desktop or public network is used.

A controlled mutation changed the revision equality guard to allow a newer revision through. The stale snapshot assertion failed with exit 101. The source was restored before verification. The local focused profile includes 111 product lines previously missed by the reference line sets in backend.rs.

[Windows CI on 13d62d46](https://github.com/FlintChat/Flint/actions/runs/53225790201/job/164826972299) reported OS error 183 from two parallel sound workers. PID and clock tick could coincide. Each worker now atomically acquires its own temporary directory, held until shutdown. One new case checks that both workers can read their separate bundled files, dropping the first cleans only its files, and the second can still start a different sound. Output is synthetic silence to FFmpeg's null muxer. No host playback or production credentials.

Repeated the stale-snapshot negative control on fa5618ae. In backend.rs, the comparison self.call_revision.load(Ordering::Acquire) == revision was temporarily changed to >= revision. Only the matching snapshot case was run against the mutation. It observed an unexpected event. The file was restored byte-for-byte before running all 14 cases.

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
      "environment": "MSVC 1.98.0, local loopback. 14 passed in 0.76s. Exit 0.",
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
    },
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --example call-sounds-preview -- call_sounds::callback_tests::overlapping_workers_keep_independent_bundled_sounds_until_drop --exact --nocapture",
      "environment": "Windows MSVC 1.98.0. Original code, controlled timestamp collision in a local copy. Exit 101.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-calls10.md",
      "reason": "Expected negative control reproduced OS error 183 and a disconnected callback. The timestamp substitution was restored before the fix."
    },
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --example call-sounds-preview --bin screenshare -- call_sounds::callback_tests:: --test-threads=6",
      "environment": "Windows MSVC 1.98.0. Atomic allocation, six tests passed in both targets in parallel. Exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-calls10.md"
    },
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "node .github/scripts/test-evidence.mjs run screenshare/artifacts/ci/workspace-client.json -- cargo +1.98.0 test --package screenshare --locked --manifest-path screenshare/Cargo.toml --all-targets",
      "environment": "Windows Actions on 13d62d46, wrapper exit 1.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53225790201/job/164826972299",
      "reason": "Parallel sound workers collided during temporary directory creation before this fix."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --jobs 3 -- backend::call_lifecycle_tests::a_stale_snapshot_and_an_unrelated_hangup_cannot_remove_the_latest_offer --exact --test-threads=1",
      "environment": "MSVC 1.98.0, intentional revision guard mutation, exit 101.",
      "result": "FAIL",
      "reason": "Expected failure of the empty event assertion for a stale snapshot. Temporary mutant restored.",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-calls10.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --jobs 3 -- backend::call_lifecycle_tests:: --test-threads=1",
      "environment": "MSVC 1.98.0, restored source, 14 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-calls10.md"
    }
  ],
  "limitations": [
    "Local comparison uses matching source lines from 53199607034 and the subsequent events tests. Verify the net change after a full main scan.",
    "Local raw logs are not committed. The example and client share the same six test definitions."
  ]
}
```
