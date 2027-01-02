## Summary

[Ubuntu job 164978019170](https://github.com/FlintChat/Flint/actions/runs/53273065095/job/164978019170) failed after dropping the test store. The CLI returned busy on a call that required success. A descriptor retained briefly by a concurrent fork could account for the failure. The original Linux interleaving was not observed directly.

Run the three lock-sensitive CLI cases individually in bounded child processes while keeping the parent suite parallel. Verify exactly one test ran in each child. Keep the existing immediate post-drop checks without retries. The child inherits the LLVM profile setting. No new test definitions and no change to production locks. Local logs are not committed.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 test --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test cli -- --test-threads=8",
      "environment": "Windows MSVC after restore, 16 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-lock11.md"
    },
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test cli --lcov --output-path E:/Temp/flint-lock11.lcov -- --test-threads=1",
      "environment": "MSVC LLVM, 16 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-lock11.md"
    },
    {
      "platform": "Windows",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 test --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test cli -- recovery_respects_store_lock_then_reports_incomplete_stage_without_deleting_it --exact --nocapture",
      "environment": "Windows MSVC with drop(store) replaced by let _retained_store = store. Exit 101 before and after isolation.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-lock11.md",
      "reason": "Expected negative control confirmed that holding the lock still fails the success assertion. Restored source verified."
    },
    {
      "platform": "Linux",
      "area": "client",
      "kind": "automated",
      "command": "cargo +1.98.0 test --workspace --exclude screenshare --locked --manifest-path screenshare/Cargo.toml --all-targets",
      "environment": "Ubuntu hosted runner",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux verification requires the attached CI run."
    }
  ],
  "limitations": [
    "Local negative controls prove the assertions still catch a retained lock. They do not prove the cause of the one transient hosted failure."
  ]
}
```
