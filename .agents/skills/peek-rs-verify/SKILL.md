---
name: peek-rs-verify
description: >-
  Runbook for building, testing, packaging, smoke-checking, benchmarking zero-copy
  GPU interop, probing bundled libmpv-2.dll capabilities, and running non-playback
  visual QA on f:\peek-rs (Windows x64). Use before claiming rendering, motion,
  shader, playback, or packaging changes complete in f:\peek-rs.
---

# `peek-rs` Windows Build, Probe & QA Runbook

## 1. Per-Command Environment Setup (PowerShell)

Always prepend Cargo to `PATH` and clear stale shell proxies per invocation (never edit global env or `~/.gitconfig`):

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Remove-Item Env:HTTP_PROXY, Env:HTTPS_PROXY, Env:ALL_PROXY -ErrorAction SilentlyContinue
$env:NO_PROXY = '*'
```

## 2. Test & Package Chain

1. Full workspace tests (**78/78**, 0 warnings; covers all 9 WGSL shaders via `naga` incl. `loading_spinner.wgsl` & `poster.wgsl`, 12-slot refract config, `MpvRenderSession` GPU interop test pattern, dock scrub, `ScrollSpring` / overscroll / hover deferral, floating rail arrows, cache pinning, API, storage, Win32, player HUD curves / breakpoints / liquid slider events):
   `cargo test --workspace --no-fail-fast -- --nocapture`
   *(Note: `[peek-mpv] optional option osc=no ignored: mpv command error (-5)` is expected on bundled `libmpv-2.dll`.)*
2. Release bundle (`f:\peek-rs\dist\PEeK-rs-x64\`):
   `pwsh -File f:\peek-rs\scripts\package_windows.ps1`
   Verify output lists `PEeK.exe`, `libmpv-2.dll`, `THIRD_PARTY_NOTICES.txt`, and `README.txt`. *(Note: default parameters point to local `f:\peek-rs` / `f:\embyplayer`; CI must pass explicit `-OutDir`, `-LibMpvPath`, and `-ThirdPartyPath`, or derive the repo root from `$PSScriptRoot`.)*

## 3. Smoke, Render API & Zero-Copy Interop Verification

- **App Smoke**: `f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --smoke`
  Confirm exit code `0`, `gpu_backend_selected` (`vulkan`, fallback `dx12`), `peek_app_boot` (`mpv_found: true`), and `window_hwnd_ready` (`hwnd_nonzero: true`).
- **Offline Player Visual QA (`--test-player`)**: Launch `PEeK.exe --test-player` (draws offline SMPTE color bars via `MpvRenderSession::render_test_pattern()`, zero media playback; seeded with fake episodes / chapters / tracks / buffer head) and capture screenshots to verify 16:9 letterbox on pure black, zero navigation dock, the original-parity HUD (bare title + `PEEK PRIVATE CINEMA` caption, `DIRECT PLAY │ 原画 ▾` badge, crystal control island with chapter rail, buffered timeline + chapter ticks, Spotlight Gold play button, icon control row, keycap tooltips) and live Liquid Glass refraction. `PEEK_TEST_PLAYER_PANEL` opens one state directly: `diag` (default, shows the `PLAYBACK DIAGNOSTICS` card with `interop-d3d11`) | `rate` | `audio` | `subs` | `episodes` | `chapters` | `quality` | `hover` (time bubble) | `autohide` (real 3s auto-hide countdown; wake by moving the pointer into the window). Capture at 1280×800, 1880×960 and the 720×520 minimum window.
- **Zero-Copy GPU Interop Benchmark (Mandatory after touching `peek-mpv/src/render_session.rs`, `peek-gpu` video surface, `vendor/iced_wgpu`, or `libmpv-2.dll`)**:
  `cargo run --release -p peek-spike -- --interop-bench`
  Verify `mpv_render_api_probe` returns `0` for `vo_libmpv`/`init`/`rc_create`/`rc_render`, and both Vulkan & DX12 report `all_pixels_ok: true` with `cpu_bytes_per_frame: 0`.
- **Playback Failure Triage**: Check `%LOCALAPPDATA%\PEeK\logs\playback_diagnostics.log` first (redacted). For deep mpv logs, run locally with `$env:PEEK_MPV_LOG='1'`, triage `%LOCALAPPDATA%\PEeK\logs\mpv_runtime.log`, and delete it afterward (raw `log-file` echoes `api_key=`).
- **Scroll & Overscroll Triage**: Run with `$env:PEEK_DEBUG_SCROLL='1'` to print `[scroll_wheel]`, `[scroll_draw]`, and `[overscroll_translate]` physics frames to stderr (silent by default).

## 4. Non-Playback Visual QA

- **Hard Safety Rule**: Never trigger video playback on `PEeK.exe`.
- Store capture scripts and PNGs strictly under `<Artifact Directory>/scratch/`.
- Delegate multi-frame or large-context PNG inspection to a read-only `research` subagent returning text-only verdicts.
- **Real Window Discovery**: Never rely on `$proc.MainWindowHandle` (may match a `0×0` hidden helper window); enumerate HWNDs via `EnumWindows` filtering `GetWindowThreadProcessId == pid && IsWindowVisible && width >= 400 && height >= 300`.
- **Focus-Safe Capture**: Windows blocks background `SetForegroundWindow`; temporarily apply `SetWindowPos(HWND_TOPMOST)` before `CopyFromScreen` and always restore `HWND_NOTOPMOST` plus the original cursor position in `finally {}`.
- **Safe Clicks & PowerShell Return Hygiene**: When entering Detail, click title text or upper artwork far from bottom-right quick-play (`(right - 46, bottom - 48)`). Do not trust unfiltered pixel-diff centroids for floating rail arrows (hovered cards shift the centroid); compute exact geometry (`x = width - pad - inset - btn / 2`). Inside PowerShell helpers returning paths, log with `Write-Host` (not `Write-Output`) so stdout text is not concatenated into the return value.
- **Quantitative Diff & RGB Proof**: Record multi-frame pixel-diff percentages (`f0→top`, `top→settled`, `f0→settled`, `f1→f2→f3`, `rest→hover`) and `GetPixel` samples alongside text-only visual QA to catch zero-motion captures and contrast regressions immediately.
- Note on synthetic input: Win32 `PostMessage` does not establish real mouse capture, so dock drag-to-scrub feel must be verified with unit tests plus a real mouse check by the user.

## 5. Pre-Commit Hygiene, Proxy-Safe Git Sync & Windows Release CI

- Before committing, verify `git diff --cached --name-only` contains zero `dist/`, `target/`, `*.sqlite*`, `*.dll`, `*.exe`, `*.log`, or `*.pdb` files, and run a regex scan for accidental LAN IPs or tokens (`api_key=`, `X-Emby-Token=`).
- Never edit global `~/.gitconfig` to work around a stale proxy. Inspect active Windows proxy (`HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings` / `Env:HTTPS_PROXY`) and pass `-c http.proxy=<active> -c https.proxy=<active>` per `git ls-remote` / `git push` invocation.
- **GitHub Actions `windows-latest` Release CI**: Headless GitHub runners lack a GPU adapter and local `libmpv-2.dll`; run unit tests with `--skip render_session_inits_gpu_interop_and_draws_test_pattern --skip headless_libmpv_lifecycle_and_properties`, fetch a pinned `libmpv-2.dll` release for packaging, and emit both Portable `.zip` and Inno Setup installer `.exe` release assets.
