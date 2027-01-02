## Summary

[Windows failure on main](https://github.com/FlintChat/Flint/actions/runs/53216952181/job/164798466049) reproduced by keeping the preferences destination open while the worker attempted the atomic replace. A separate local Windows probe returned error 5 on the held file, then succeeded after close. The race was independently reproduced in the headless UI test and the perturbation was removed.

The tests now observe completion of the existing worker save before opening the JSON once. Keep the two-second UI deadline and original production write behavior. A Windows-only regression locks a disposable file and requires both an error and preservation of the old bytes. The GUI target uses the software renderer and a temporary directory.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --test gui_zip_ui --jobs 3",
      "environment": "MSVC 1.98.0, 12 passed in parallel, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-sidebar10.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --test gui_zip_ui --jobs 3 -- --test-threads=1",
      "environment": "MSVC, 12 passed serially, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-sidebar10.md"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "client",
      "command": "cargo +stable test --locked --manifest-path screenshare/Cargo.toml -p screenshare --bin screenshare --jobs 3 -- sidebar_image:: --test-threads=1",
      "environment": "MSVC, 9 passed, exit 0.",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "docs/audits/coverage-sidebar10.md"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "client",
      "command": "cargo +1.98.0 test --locked --manifest-path screenshare/Cargo.toml -p screenshare --test gui_zip_ui",
      "environment": "GitHub Actions ubuntu-24.04",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none before PR creation",
      "reason": "Linux runner required. See the attached PR checks for hosted results."
    }
  ],
  "limitations": [
    "Local negative control on the original test exited 101 at the same persistence deadline when an open reader overlapped the save. Raw local logs are not included. No interactive UI or device used."
  ]
}
```
