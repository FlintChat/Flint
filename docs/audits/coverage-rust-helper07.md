## Summary

Run real disposable child processes to check owner callbacks, timeout cleanup, stale startup acknowledgments and invalid paired trust identities. Nine new cross-platform cases plus five Linux tests covering owned restart context capture, wrong user and image, profile restrictions, allowed environment encoding and service origins. Linux cases read only a temporary child created with env_clear. No elevated restart is invoked. Follow-up review added independent PID checks, bounded readiness and a file lock probe after timeout. A controlled mutation allowing non-hex characters failed two runs with exit 101, then the original production file was restored and checked.

The Windows process_output suite went from 2 to 11 passing tests. Matching library tests added 8 more passes. Focused process.rs counters increased from 64 to 239 hits out of 336. Combining matching unit and integration test line sets gives 232 to 285 previously measurable product lines, a net 53. These local line sets are not an overall Sonar result.

First Linux support run failed while reading the newly spawned owner profile. The revised fixture requires the owned child to acknowledge an input byte sequence before checking its process environment. A bounded handshake replaces assumptions about scheduler timing. The production context check remains single-shot.

[Linux support](https://github.com/FlintChat/Flint/actions/runs/53161649284/job/164623481538) then passed all five restart context cases. Addressed the CodeRabbit follow-up by recording the fixture PID under the lock and checking for a missing Linux proc entry after timeout. A terminated zombie releases its lock but retains that entry.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test process_output --lcov --output-path E:/Temp/helper07-evidence/review.lcov",
      "environment": "Windows MSVC, isolated temporary children. 11 passed, 7.83 seconds",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/helper07-evidence/review.json"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --lib --lcov --output-path E:/Temp/helper07-evidence/processlib.lcov -- process::tests::",
      "environment": "Windows MSVC, 8 passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/helper07-evidence/processlib.lcov"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p orbitchat-update --test process_output",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p orbitchat-update --lib process::restart_capture::",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --workspace --exclude screenshare --locked --manifest-path screenshare/Cargo.toml --all-targets",
      "environment": "Ubuntu 24.04 initial run on 1e364963",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53160971917/job/164621208583",
      "reason": "Four Linux context cases passed. Live profile acquisition failed before the explicit readiness handshake was added."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 llvm-cov --locked --offline --manifest-path screenshare/Cargo.toml -p orbitchat-update --test process_output --lcov --output-path E:/Temp/helper07-evidence/reaping.lcov",
      "environment": "Windows MSVC after PID checks, 11 passed. Linux-only reaping assertion pending.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/helper07-evidence/reaping.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --workspace --exclude screenshare --locked --manifest-path screenshare/Cargo.toml --all-targets",
      "environment": "Ubuntu 24.04 on de093e67, includes 5 passing profile capture tests",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53161649284/job/164623481538"
    }
  ],
  "limitations": [
    "No production binaries launched. Linux executable identity and OS locks require CI. No change to public release, coverage configuration or exclusions."
  ]
}
```
