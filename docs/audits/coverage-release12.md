## Summary

Seventeen local fixture tests exercise Arch metadata, Windows inventory validation, immutable directory conflicts, stale handoff and rollback checks. Inputs and test identities are temporary and restricted to the test authority. All calls to publication routines require rejection inside disposable directories. No production credential, previously signed package or external service used.

The narrow library baseline went from 90 to 606 hits of 909 lines after adding the integration target. The better comparison is the matched full reports from Ubuntu 53213177761 and Windows 0d9d64d1. The focused run hit 69 lines missed in each, with identical source and executable line keys. This number is not added to the main result.

Independent review added an explicit absence check for the case without rollback data, distinct from unreadable files. Where data exists the assertion compares the actual bytes.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-release --lib --lcov --output-path E:/Temp/flint-release12-evidence/baseline.lcov -- --test-threads=3",
      "environment": "Windows MSVC 1.98.0, baseline 4 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-release12.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-release --lib --test fixture_releases --lcov --output-path E:/Temp/flint-release12-evidence/restored.lcov -- --test-threads=3",
      "environment": "Windows MSVC 1.98.0, restored code, 21 passed in 4.51s, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-release12.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-release --lib --test fixture_releases --lcov --output-path E:/Temp/flint-release12-evidence/mutant.lcov -- --test-threads=3",
      "environment": "MSVC isolated negative control, exit 101.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-release12.md",
      "reason": "Changed >65536 to >=65536 in the Arch bound and marker.schema != 1 to == 0. Two intended failures. Restored source checked byte for byte."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 clippy --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-release --test fixture_releases --no-deps -- -D clippy::correctness",
      "environment": "Windows MSVC, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-release12.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p orbitchat-release --test fixture_releases",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "The local environment is Windows. See the attached hosted checks for Linux execution."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-release --lib --test fixture_releases -- --test-threads=3",
      "environment": "Windows MSVC after review, four existing and seventeen new cases passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-release12.md"
    }
  ],
  "limitations": [
    "Fixture-only verification. Real platform signing is outside this scope. Raw local logs are not committed."
  ]
}
```
