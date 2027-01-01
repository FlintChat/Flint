## Summary

Enable four existing Linux synthetic audio and offscreen Qt tests in the existing feature run. Four exact Rust SFU tests share a disposable, unprivileged LiveKit server with separate local grants and rooms. No host devices or published container ports. Accumulate profiles on one runner before exporting a single stable LCOV. Keep the existing source SHA, scanner and required controls.

The baseline Linux coverage step at a33b4250 recorded 1,514 passed executions and 28 ignored. One Qt file-drop test already ran separately with C++ instrumentation. Of the remainder, four are headless candidates and three use the isolated SFU. A new fourth SFU test verifies H.264 replacement with actual decoded images and removal of the local FFmpeg process. Other cases still need 9 external fixtures, 4 private Pulse environments, 3 GPU/GBM environments, 3 isolated updater environments and 1 benchmark. Twelve Python tests check grant scoping, cleanup, precise case selection, loopback forwarding and failure reporting.

CodeQL flagged the temporary issuer in the initial server configuration. The issuer is now passed privately to the disposable container via LIVEKIT_KEYS, never rendered into YAML, command arguments or native test output. The failure-path regression checks the config and runner environment.

[Initial hosted attempt](https://github.com/FlintChat/Flint/actions/runs/53158591622) passed both lavfi cases, FFplay and the offscreen font check. Docker rejected the static node IP on an automatically allocated subnet. The runner now creates an explicit private subnet and retries only a Docker IPAM collision. Review added strict process-list validation and bounded cleanup on a failed connection.

[Linux on 5a91b7ef](https://github.com/FlintChat/Flint/actions/runs/53160766800/job/164620587143) confirmed all four headless cases and all four exact SFU cases, including decoded H.264 frames and replacement teardown. Artifact 18411446166 contains 1,074/1,644 RTC lines hit versus 326/1,644 on b8829794. This comparison predates the #460 sync. The new main revision needs its own analysis.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "python -m unittest discover -s screenshare/tests/support -p test_run_local_sfu.py",
      "environment": "Windows Python, 12 passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-sfu07.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --lib --features synthetic-media-tests --jobs 4 -- --ignored --exact --test-threads=1 microphone::tests::saved_gain_applies_to_the_first_captured_samples microphone::tests::synthetic_capture_applies_live_gain_and_mute audio_playback::tests::windows_player_command_accepts_stereo_without_host_audio",
      "environment": "Windows Rust 1.98.0, FFmpeg 8.1 SDL dummy, three passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-headless07.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/screenshare.yml",
      "environment": "Windows actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-sfu07.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_sfu.py --coverage",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "integration",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --features synthetic-media-tests --test synthetic_session --no-run",
      "environment": "Windows MSVC compile only. Runtime verification requires the isolated Linux SFU.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/sfu07-verify.log"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_sfu.py --coverage",
      "environment": "Ubuntu hosted, e5fe0504 first attempt",
      "result": "FAIL",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53158591622/job/164613737240",
      "reason": "Docker rejected the original automatic subnet. Fixed in follow-up, see latest checks."
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 screenshare/tests/support/run_local_sfu.py --coverage",
      "environment": "Ubuntu 24.04 at 5a91b7ef, four exact SFU cases passed",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "https://github.com/FlintChat/Flint/actions/runs/53160766800/job/164620587143"
    }
  ],
  "limitations": [
    "No physical camera, screen or audio capture. The actual SFU and offscreen Qt runs require hosted Linux. Headless results are not physical-device acceptance."
  ]
}
```
