# Desktop chat callbacks, 2027-01-01

Base `cead58a51b84701658c5e0096eb7da73d0a999a0`. Eleven Windows tests passed
with zero failures, zero ignored and 152 filtered. The tests exercise Slint
callbacks headlessly with DemoBackend, including invitation replay, hangup,
media state, cross-conversation isolation, edit recovery and stale identity
cleanup. No physical capture or external services were used.

The focused LLVM run hit 1,346 lines in `screenshare/src/chat.rs`. Of those,
271 lines in the unchanged interval 530–2672 had no hits in the previous
Windows workspace report `flint-rust-442.lcov`. This comparison is local only.
The focused run does not measure workspace or SonarQube overall coverage.

## Recorded task timings

Window (explicit task boundaries): 310.642s; measured command coverage: 132.082s; outside measurements: 178.560s.

Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.

| Step | Seconds | Outcome |
| --- | ---: | --- |
| chat | 132.082 | PASS |

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--bin\", \"screenshare\", \"--lcov\", \"--output-path\", \"E:/Temp/fchat01e/chat.lcov\", \"--\", \"chat::state_tests\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:\\Temp\\fchat01e\\chat.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare -- chat::state_tests",
      "environment": "No supplied process receipt",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none",
      "reason": "No execution receipt for this platform in the selected evidence directory."
    }
  ],
  "limitations": [
    "Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.",
    "This report does not infer GUI/device acceptance or hosted CI success. DemoBackend tests do not exercise physical media capture or network calls."
  ]
}
```
