param(
    [string]$OutDir = "",
    [string]$LibMpvPath = "f:\embyplayer\build\windows\x64\runner\Release\libmpv-2.dll",
    [string]$ThirdPartyPath = "f:\embyplayer\build\windows\x64\runner\Release\THIRD_PARTY_NOTICES.txt",
    [switch]$SkipBuild,
    [switch]$RequireLibMpv
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $RepoRoot "dist\PEeK-rs-x64"
}

if ($env:GITHUB_ACTIONS -ne "true") {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    Remove-Item Env:HTTP_PROXY, Env:HTTPS_PROXY, Env:ALL_PROXY -ErrorAction SilentlyContinue
    $env:NO_PROXY = '*'
}

Push-Location $RepoRoot
try {
    if (-not $SkipBuild) {
        cargo build --release -p peek-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    }

    $exeSrc = Join-Path $RepoRoot "target\release\peek-app.exe"
    if (-not (Test-Path $exeSrc)) {
        throw "Release binary not found at $exeSrc"
    }

    if (Test-Path $OutDir) { Remove-Item $OutDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

    Copy-Item $exeSrc (Join-Path $OutDir "PEeK.exe") -Force

    if (-not [string]::IsNullOrWhiteSpace($LibMpvPath) -and (Test-Path $LibMpvPath)) {
        Copy-Item $LibMpvPath (Join-Path $OutDir "libmpv-2.dll") -Force
    } elseif ($RequireLibMpv) {
        throw "Required libmpv-2.dll not found at $LibMpvPath"
    } else {
        Write-Warning "libmpv-2.dll not found at $LibMpvPath"
    }

    $noticeDest = Join-Path $OutDir "THIRD_PARTY_NOTICES.txt"
    if (-not [string]::IsNullOrWhiteSpace($ThirdPartyPath) -and (Test-Path $ThirdPartyPath)) {
        Copy-Item $ThirdPartyPath $noticeDest -Force
    } else {
        @"
PEeK (Rust + iced_wgpu) - Third-Party Notices

This distribution bundles or links against third-party open-source software:

1. PEeK desktop client
   - Built with Rust, iced 0.14.0 (with local iced_wgpu patch), wgpu 27.0.1, tokio, reqwest, rusqlite, image, and windows-rs.

2. libmpv-2.dll
   - Upstream binary build: media-kit/libmpv-win32-video-build (release tag 2023-09-24, git-652a1dd)
   - Source & build scripts: https://github.com/media-kit/libmpv-win32-video-build
   - Upstream mpv project: https://github.com/mpv-player/mpv
   - License: Subject to the LGPL-2.1+ / GPL-2.0+ terms of the upstream mpv and FFmpeg build.
"@ | Set-Content -Encoding UTF8 $noticeDest
    }

    @"
PEeK (Rust + iced_wgpu) - Windows x64 Portable Build

Defaults:
- GPU Backend: Vulkan (automatic fallback to DX12 if Vulkan is unavailable)
- Override backend: set WGPU_BACKEND=dx12 or WGPU_BACKEND=vulkan before launching
- Data directory: %LOCALAPPDATA%\PEeK\peek_rs.sqlite (tokens stored in Windows Credential Manager)
- Diagnostics log: %LOCALAPPDATA%\PEeK\logs\playback_diagnostics.log (redacted, 1 MiB rotation)
- Smoke check: .\PEeK.exe --smoke
"@ | Set-Content -Encoding UTF8 (Join-Path $OutDir "README.txt")

    $files = Get-ChildItem $OutDir -File | Select-Object Name, @{N='MB';E={[math]::Round($_.Length/1MB,2)}}
    $totalMb = [math]::Round(($files | Measure-Object -Property MB -Sum).Sum, 2)
    $files | Format-Table -AutoSize
    Write-Output "Total bundle size: $totalMb MB at $OutDir"
} finally {
    Pop-Location
}
