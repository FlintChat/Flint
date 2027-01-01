## Summary

Use nightly-2026-12-31 (installed manifest, rustc 528ecff3e) and cargo-llvm-cov 0.9.4 for an optional experiment. A workflow-only PR check runs the update core. Manual dispatch measures the workspace. No changes to stable compilers, Sonar inputs, merge policy, secrets or caches. Upload only source SHA and raw experimental reports.

Windows update-core ran 89 tests. LLVM measured 2,681/3,394 lines, 239/355 functions, 2,917/4,126 regions and 571/850 branches. Raw LCOV has 575 positive BRDA records and 32 missing count markers. The four-hit mismatch comes from install.rs. The upstream [parser](https://github.com/SonarSource/sonar-rust/blob/76876992e964aadbbe80a40e88c1a31b881a727b/sonar-rust-plugin/src/main/java/org/sonarsource/rust/coverage/LcovParser.java) expects numeric counts. The Cloud service reports Rust Enterprise 2.2.0.2669. It has no Rust conditions in the main baseline. Do not publish this experiment as verified Sonar branch coverage.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +nightly llvm-cov --branch --locked --manifest-path screenshare/Cargo.toml -p orbitchat-update-core --all-targets --lcov --output-path E:/Temp/flint-branch-core07.lcov -- --test-threads=1",
      "environment": "Nightly 2026-12-31 LLVM 23.1.8 on Windows, 89 passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-branch-core07.lcov"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "cargo +nightly llvm-cov report --branch --manifest-path screenshare/Cargo.toml -p orbitchat-update-core --json --summary-only --output-path E:/Temp/flint-branch-core07-p.json",
      "environment": "Windows, summarized same profiles and exercised comparison step",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-branch-core07-p.json"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/rust-branch-coverage.yml",
      "environment": "Windows actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-nightly07.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "cargo +nightly-2026-12-31 llvm-cov --branch --manifest-path screenshare/Cargo.toml -p orbitchat-update-core --locked --all-targets --lcov --output-path branches.lcov -- --test-threads=1",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "The stable Rust 1.98 and 1.99 compiler probes rejected -Zcoverage-options=branch as expected. No experimental results imported. Full workspace dispatch needs the workflow on the default branch."
  ]
}
```
