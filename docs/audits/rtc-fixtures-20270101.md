# Synthetic RTC tests, 2027-01-01

Base `ab67ead2143e7923834198c5ccc4b275bfc8fa61`. Eight new cases cover
disposable fixture origin and claim checks, tone continuity, I420 color bars,
the capture startup timeout and consent revocation. Test-only helpers share
the same checks and signal generation as the synthetic transport.

The Windows RTC filter passed 21 tests with zero failures, 123 filtered out,
and two existing ignored LiveKit tests requiring an owned SFU. No host devices,
external service or release credentials were used. This does not test LiveKit
authentication or remote publication.

The focused LCOV report records 73/188 lines and 7/20 functions in
`rtc_synthetic.rs` compared with 0/146 and 0/16 in the earlier full Windows
report. Extracting helpers changed the denominator. The equivalent reduction
in missed lines for that file is 31. `rtc.rs` remained at 237/1747 lines.
The scanner and target OS may measure different sets of executable lines.

## Recorded task timings

Window (explicit task boundaries): 207.529s; measured command coverage: 78.866s; outside measurements: 128.663s.

Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.

| Step | Seconds | Outcome |
| --- | ---: | --- |
| rtc | 78.866 | PASS |

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--features\", \"synthetic-media-tests\", \"--lib\", \"--lcov\", \"--output-path\", \"E:/Temp/frtc01e/rtc.lcov\", \"--\", \"rtc::\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:\\Temp\\frtc01e\\rtc.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- rtc::",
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
