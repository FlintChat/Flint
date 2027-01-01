# Rust coverage checkpoint, batch 3

The combined run at 9344e9a5 exercised 60 new test definitions across two
iterations. There were 1235 passed executions, zero failures, and 20 ignored.
The same shared modules are included by multiple targets. Two preliminary
PowerShell invocations produced reports but did not return reliable shell exit
codes. The final rerun recorded Cargo exit 0 directly. All 87 source records
belonged to the same worktree.

| Windows LLVM | Covered lines | Covered functions |
| --- | ---: | ---: |
| Previous batch 1 | 24002/35087 | 2385/3663 |
| Combined through batch 3 | 25063/35119 | 2488/3671 |
| screenshare/src | 20151/28520 | 2082/3025 |
| update-core | 2853/3484 | 250/355 |
| update-helper | 1212/1877 | 111/157 |
| release-tool | 847/1238 | 45/134 |

The 30 tests in this iteration cover 12 login cases, eight profile cases
and ten update-controller cases. One update-controller test is Linux-only.
The Windows file totals were login.rs 399/408, profile.rs 565/769 and
updates.rs 374/598. The stable LCOV has no reliable branch data.

## Summary

Verify login and profile synchronization, update checks, storage errors, recovery and headless interactions. Includes the native changes in batch 2.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --lcov --output-path E:/Temp/flint-rust-verified03.lcov -- --test-threads=1",
      "environment": "Rust 1.98.0, owned synthetic media, dummy SDL drivers",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-rust-verified03.lcov and flint-rust-verified03.exit (0)"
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
      "reason": "The hosted workflow covers Linux including platform-only cases."
    }
  ],
  "limitations": [
    "No real account, production signing material, devices or update publication. Twenty existing ignored test executions retain their external prerequisites.",
    "Counts in src/ include any inline test code reported by LLVM. The corresponding Sonar file totals can differ."
  ]
}
```
