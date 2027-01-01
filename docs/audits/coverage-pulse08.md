## Summary

Run four existing Linux audio cases using fresh PulseAudio daemons and private sockets on the disposable hosted runner. Load only null sinks and synthetic sources without opening host audio. Confirm active private generators before and after the filtering test. Require a stop request for the enumeration failure case. Append exact named runs to the same stable LLVM profiles and export LCOV once. Independent review covered sink ownership, environment isolation and child cleanup.

[The first Linux attempt](https://github.com/FlintChat/Flint/actions/runs/53167711818/job/164642439491) failed the existing initial-gain assertion before reaching the PulseAudio runner. Its peak comparison depended on independent sessions of adaptive echo processing. The revised test compares the first 20 processed blocks of that exact synthetic session against native output sample by sample at 100%, 0% and 35%. It requires zero for mute and permits at most one PCM unit of rounding elsewhere. The observation path exists only under cfg(test). A controlled full-volume mutation at 35% failed in frame zero. After restoring the code five consecutive repetitions passed.

In response to review, CI reports bounded Rust locations and compiler codes instead of echoing arbitrary native logs. The new exit-101 regression failed before that change and now passes.

[Linux on fa91c595](https://github.com/FlintChat/Flint/actions/runs/53170306314/job/164650682908) passed the initial gain case and all four exact PulseAudio tests in separate private sessions. Compared with e268983e, screen_audio_linux.rs increased from 47/247 to 230/247 lines and audio_playback.rs increased from 155/274 to 251/274. Follow-up review added a nonzero pre-gain assertion even at mute, verified on Windows. The subsequent head requires its own CI result.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "python -m unittest discover -s screenshare/tests/support -p test_run_local_pulse.py",
      "environment": "Windows Python. Ten runner tests passed after the diagnostic regression was added.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-pulse08.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/screenshare.yml",
      "environment": "Windows, actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-pulse08.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_pulse.py --coverage",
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
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- microphone::tests::saved_gain_applies_to_the_first_captured_samples --exact --ignored --test-threads=1",
      "environment": "Windows MSVC, synthetic FFmpeg and WebRTC, five consecutive passes after mutation.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/gain-pulse08-restored4.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 llvm-cov --locked --manifest-path screenshare/Cargo.toml --workspace --all-targets --features synthetic-media-tests --no-report -- --test-threads=1",
      "environment": "Ubuntu 24.04 on 359b8f51.",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53167711818/job/164642439491",
      "reason": "Independent input peak comparison failed at 35%. Follow-up pairs each frame with its own processed samples."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_pulse.py --coverage",
      "environment": "Ubuntu 24.04 at fa91c595, 4/4 private daemon cases passed.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53170306314/job/164650682908"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --lib -- microphone::tests::saved_gain_applies_to_the_first_captured_samples --exact --ignored --test-threads=1",
      "environment": "Windows MSVC after verifying audible synthetic input even when muted.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/gain-pulse08-audible.log"
    }
  ],
  "limitations": [
    "Local harness tests check isolation and control flow. Live null sinks and filtering require the Linux CI job. No desktop sound server used."
  ]
}
```
