## Summary

Twelve headless cases exercise actual Slint callbacks for inline playback, stale results, volume, fullscreen and ownership when switching attachments or conversations. Silent, locally generated FFV1 media checks seeking between red and blue frames, restart and decoder failure after losing the source. Two deliberate mutations removed the conversation ownership and generation checks. Two assertions failed as intended with exit 101. The restored sources passed with matching checksums.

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
    }
  ],
  "limitations": [
    "Two targets share twelve definitions. No capture, audio device, desktop GUI or live network used."
  ]
}
```
