param(
    [string]$OutDir = "f:\peek-rs\dist\PEeK-rs-x64",
    [string]$LibMpvPath = "f:\embyplayer\build\windows\x64\runner\Release\libmpv-2.dll",
    [string]$ThirdPartyPath = "f:\embyplayer\build\windows\x64\runner\Release\THIRD_PARTY_NOTICES.txt"
)

$ErrorActionPreference = "Stop"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Remove-Item Env:HTTP_PROXY, Env:HTTPS_PROXY, Env:ALL_PROXY -ErrorAction SilentlyContinue
$env:NO_PROXY = '*'

Push-Location "f:\peek-rs"
try {
    cargo build --release -p peek-app
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    if (Test-Path $OutDir) { Remove-Item $OutDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

    Copy-Item "f:\peek-rs\target\release\peek-app.exe" (Join-Path $OutDir "PEeK.exe") -Force
    if (Test-Path $LibMpvPath) {
        Copy-Item $LibMpvPath (Join-Path $OutDir "libmpv-2.dll") -Force
    } else {
        Write-Warning "libmpv-2.dll not found at $LibMpvPath"
    }
    if (Test-Path $ThirdPartyPath) {
        Copy-Item $ThirdPartyPath (Join-Path $OutDir "THIRD_PARTY_NOTICES.txt") -Force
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
