## Summary

Add ten deterministic Slint profile image cases plus one Linux chooser protocol test. Check saved preferences, migration without echoing uploads, account isolation, stale removal, crop and alpha behavior. Wire the cases into the main binary only. The Linux child uses a private executable directory, no desktop display, owned chooser fixtures and a software-rendered window.

Windows LLVM covered 533/729 executable lines in profile.rs in the focused run. That includes 69 missed by the earlier local workspace09 report (540/729, identical executable set). This is a local comparison and no cross-commit coverage is uploaded.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --lcov --output-path E:/Temp/flint-profile11-evidence/restored.lcov -- profile_ --test-threads=3",
      "environment": "Windows Rust 1.98, 45 passed including 10 new definitions, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-profile11.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --bin screenshare --lcov --output-path E:/Temp/flint-profile11-evidence/mutant.lcov -- profile_image_tests:: --test-threads=3",
      "environment": "MSVC isolated negative control, exit 101.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-profile11.md",
      "reason": "Removed the legacy avatar upload guard and retained the previous image during removal. Two checks failed as intended. The source was restored byte-for-byte before the green run."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare -- profile_",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "The local environment is Windows. See the attached hosted checks for Linux execution."
    }
  ],
  "limitations": [
    "The native desktop dialog is not opened. Local logs and profiles are not committed."
  ]
}
```
