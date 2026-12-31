[CmdletBinding()]
param(
    [ValidateSet("check", "test")]
    [string]$Mode = "test",
    [string]$TargetDir = ""
)

$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path $PSScriptRoot ".." )).Path
if ([string]::IsNullOrWhiteSpace($TargetDir)) {
    $TargetDir = Join-Path $env:USERPROFILE "flint-build\target"
}
$target = [IO.Path]::GetFullPath($TargetDir)
if ($target.Length -gt 100) {
    throw "CARGO_TARGET_DIR is too long ($($target.Length) characters). Choose a short directory such as C:\flint-target."
}

Push-Location $repo
try {
    $env:CARGO_TARGET_DIR = $target
    $env:DISABLE_TELEMETRY = "1"
    Write-Host "Repository: $repo"
    Write-Host "CARGO_TARGET_DIR: $env:CARGO_TARGET_DIR"
    Write-Host "WebRTC build cache is kept below the short target directory. Do not mix it with a custom LK_CUSTOM_WEBRTC tree."

    $metadata = cargo +1.98.0 metadata --manifest-path screenshare/Cargo.toml --locked --format-version 1 | ConvertFrom-Json
    $webrtc = $metadata.packages | Where-Object { $_.name -eq "webrtc-sys" } | Select-Object -First 1
    $webrtcBuild = $metadata.packages | Where-Object { $_.name -eq "webrtc-sys-build" } | Select-Object -First 1
    if ($webrtc) { Write-Host "webrtc-sys: $($webrtc.version)" }
    if ($webrtcBuild) { Write-Host "webrtc-sys-build: $($webrtcBuild.version)" }
    if ($env:LK_CUSTOM_WEBRTC) {
        throw "LK_CUSTOM_WEBRTC is set. Unset it or point it to one complete matching WebRTC artifact before building."
    }

    $args = @("+1.98.0", "test", "--manifest-path", "screenshare/Cargo.toml", "--lib", "--no-run", "--locked")
    if ($Mode -eq "check") {
        $args = @("+1.98.0", "check", "--manifest-path", "screenshare/Cargo.toml", "--locked")
    }
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "Cargo $Mode failed with exit code $LASTEXITCODE" }
    Write-Host "WebRTC-backed Rust $Mode passed."
}
finally {
    Pop-Location
}