# Desktop chat history and search, 2027-01-01

Base `ab67ead2143e7923834198c5ccc4b275bfc8fa61`. Ten focused Windows tests
passed, zero failed, zero ignored, 142 filtered. They exercise ChatAdapter over
loopback HTTP with an in-memory vault, temporary local files, and controlled
response timing. They cover query encoding, scope and session boundaries,
attachment filtering, invalid payloads, stale pagination, retries, reaction
ownership, cached PNG decoding and preview cancellation.

The focused LCOV report records 724 lines hit in `screenshare/src/backend.rs`.
Of these, 242 lines (2740–3456) had zero hits in the previous Windows
workspace LCOV (`flint-rust-442.lcov`). The source within this interval
was unchanged. This is a local comparison only. Hosted coverage, a full
workspace rerun and external services are outside the focused run.

## Recorded task timings

Window (explicit task boundaries): 353.425s; measured command coverage: 185.130s; outside measurements: 168.296s.

Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.

| Step | Seconds | Outcome |
| --- | ---: | --- |
| search | 185.130 | PASS |

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--bin\", \"screenshare\", \"--lcov\", \"--output-path\", \"E:/Temp/fbackend01e/search.lcov\", \"--\", \"backend::history_tests\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:\\Temp\\fbackend01e\\search.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare backend::history_tests",
      "environment": "No supplied process receipt",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none",
      "reason": "No execution receipt for this platform in the selected evidence directory."
    }
  ],
  "limitations": [
    "Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.",
    "This report does not infer GUI/device acceptance or hosted CI success."
  ]
}
```
