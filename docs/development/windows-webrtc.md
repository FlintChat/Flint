# Windows WebRTC build setup

`webrtc-sys` downloads one complete prebuilt WebRTC archive selected by the locked `webrtc-sys-build` version. The archive contains the matching WebRTC and Abseil headers. Do not copy headers from another release and do not set `LK_CUSTOM_WEBRTC` to a partial tree.

Windows `cl.exe` still has a classic path-length failure mode. A deep Git worktree can make the extracted `constexpr_parser.h` path longer than 260 characters. PowerShell may show the file while MSVC reports `C1083`. Keep Cargo's target directory short so the WebRTC scratch cache and generated C++ paths remain below the limit.

From the repository root, run:

```powershell
pwsh -NoProfile -File scripts/setup-webrtc-windows.ps1 -Mode test
```

The script pins Rust `1.98.0`, verifies the locked WebRTC packages, rejects a custom WebRTC environment, and uses `%USERPROFILE%\flint-build\target` by default. To choose another short location:

```powershell
pwsh -NoProfile -File scripts/setup-webrtc-windows.ps1 -TargetDir E:\flint-target -Mode test
```

The GitHub Actions Linux jobs use the pinned `webrtc-a6e4448` artifact and Clang 21. Local Windows uses the matching Windows archive from the same `webrtc-sys-build` release. The archive is downloaded by Cargo and should remain in the Cargo scratch cache. If the cache is suspected to be stale, run the script with a fresh target directory rather than combining files from multiple WebRTC releases.
## Coverage experiments

The stable Windows coverage command uses Rust `1.98.0` and produces an LCOV report for SonarQube. Keep `SDL_AUDIODRIVER=dummy` and `SDL_VIDEODRIVER=dummy` in the environment when running synthetic media tests.

Rust branch coverage is available only as an isolated Nightly experiment. The current verified command is:

```powershell
$env:CARGO_TARGET_DIR = "E:\flint-nightly-target"
$env:SDL_AUDIODRIVER = "dummy"
$env:SDL_VIDEODRIVER = "dummy"
cargo +nightly llvm-cov --branch --locked --manifest-path screenshare/Cargo.toml --workspace --lib --bins --features synthetic-media-tests --lcov --output-path E:\flint-rust-nightly.lcov -- --test-threads=1
```

This experiment produced LCOV `BRDA` records on the Windows toolchain. It remains informational because Nightly and branch instrumentation are unstable. The stable SonarQube import continues to use the pinned Rust toolchain and regular LCOV report.