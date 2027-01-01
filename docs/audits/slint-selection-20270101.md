# Slint selection coverage, 2027-01-01

Base commit `ab67ead2143e7923834198c5ccc4b275bfc8fa61`. The final Windows run
used the binary's Slint callbacks and software renderer with no host window,
clipboard or browser access. All eight selected tests passed, including 25
pairs of UTF-8 boundaries. The LCOV record for `screenshare/src/message_selection.rs`
contains 208/232 lines (89.66%) and 23/25 functions (92%). These are focused
local results. The initial six tests covered 160/232 lines. Adding the link
layout test exposed an incorrect Slint getter in the test, corrected before
the final run.

## Recorded task timings

Window (explicit task boundaries): 6722.430s; measured command coverage: 653.071s; outside measurements: 6069.359s.

Unmeasured time includes analysis, editing, transfers and unrecorded operations; it is not idle time.

| Step | Seconds | Outcome |
| --- | ---: | --- |
| selection | 329.800 | PASS |
| rendered | 168.578 | FAIL |
| links | 154.694 | PASS |

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--bin\", \"screenshare\", \"--lcov\", \"--output-path\", \"E:/Temp/fs01e/links.lcov\", \"--\", \"message_selection_tests\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:\\Temp\\fs01e\\links.json"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--bin\", \"screenshare\", \"--lcov\", \"--output-path\", \"E:/Temp/fs01e/rendered.lcov\", \"--\", \"message_selection_tests\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "E:\\Temp\\fs01e\\rendered.json",
      "reason": "Process exited 101; retained, including failures preceding fixes."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "[\"cargo\", \"+1.98.0\", \"llvm-cov\", \"--locked\", \"--manifest-path\", \"screenshare/Cargo.toml\", \"-p\", \"screenshare\", \"--bin\", \"screenshare\", \"--lcov\", \"--output-path\", \"E:/Temp/fs01e/selection.lcov\", \"--\", \"message_selection_tests\"]",
      "environment": "Local process receipt; CI authority is separate",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:\\Temp\\fs01e\\selection.json"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare message_selection_tests",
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
