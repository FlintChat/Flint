## Summary

Test six Linux-only cases against the existing restart validation logic. Separate private parsing helpers make it possible to provide owned data and socket fixtures without invoking a privileged helper. Check account identity and group mismatches, links, socket and permission changes, bounded delegated responses and all startup receipt identity fields. Keep the operating system checks at the same boundaries.

Independent review compared the checks and call order. The Windows suite passed eight existing process tests. New cases require the actual Linux runner.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --lib --lcov --output-path E:/Temp/context10-evidence/windowsguard.lcov -- process::tests::",
      "environment": "Windows MSVC, eight existing tests passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/context10-evidence/windowsguard.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p orbitchat-update --lib process::restart_validation::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Private Unix socket tests require Linux. No elevated process, real installer, account switch or session service was used."
  ]
}
```
