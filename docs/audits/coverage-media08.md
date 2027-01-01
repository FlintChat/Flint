## Summary

Twelve headless cases exercise actual Slint callbacks for inline playback, stale results, volume, fullscreen and ownership when switching attachments or conversations. Silent, locally generated FFV1 media checks seeking between red and blue frames, restart and decoder failure after losing the source. Two deliberate mutations removed the conversation ownership and generation checks. Two assertions failed as intended with exit 101. The restored sources passed with matching checksums.

Independent review found an unbounded fixture creation command. The new fixture uses the existing 15-second preview subprocess guard. The post-review LLVM run hit 122 media.rs lines previously missed by the local workspace08 report. This line-set comparison does not imply a main measurement.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test emoji-rendering --jobs 3 -- chat::media::callback_tests:: --test-threads=1",
      "environment": "Windows MSVC 1.98.0, silent FFmpeg, 12 passed per target.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-media08.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --test emoji-rendering -- chat::media::callback_tests::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --features synthetic-media-tests --jobs 3 --lcov --output-path E:/Temp/flint-media08-review-28b52276.lcov -- chat::media::callback_tests:: --test-threads=1",
      "environment": "Windows MSVC after adding a fixture deadline, 12 passed in 1.73s.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-media08-review-28b52276.lcov"
    }
  ],
  "limitations": [
    "Two targets share twelve definitions. No capture, audio device, desktop GUI or live network used."
  ]
}
```
