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

1. Full workspace tests (**48/48**, 0 warnings; covers all 7 WGSL shaders via `naga`, 12-slot refract config, `MpvRenderSession` GPU interop test pattern, dock scrub, `ScrollSpring` / overscroll / hover deferral, floating rail arrows, cache, API, storage, Win32):
   `cargo test --workspace --no-fail-fast -- --nocapture`
   *(Note: `[peek-mpv] optional option osc=no ignored: mpv command error (-5)` is expected on bundled `libmpv-2.dll`.)*
2. Release bundle (`f:\peek-rs\dist\PEeK-rs-x64\`):
   `pwsh -File f:\peek-rs\scripts\package_windows.ps1`
   Verify output lists `PEeK.exe`, `libmpv-2.dll`, `THIRD_PARTY_NOTICES.txt`, and `README.txt`.

## 3. Smoke, Render API & Zero-Copy Interop Verification

- **App Smoke**: `f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --smoke`
  Confirm exit code `0`, `gpu_backend_selected` (`vulkan`, fallback `dx12`), `peek_app_boot` (`mpv_found: true`), and `window_hwnd_ready` (`hwnd_nonzero: true`).
- **Offline Player Visual QA (`--test-player`)**: Launch `PEeK.exe --test-player` (draws offline SMPTE color bars via `MpvRenderSession::render_test_pattern()`, zero media playback) and capture screenshot to verify 16:9 letterbox, zero navigation dock, Spotlight Gold sliders, diagnostics badge (`interop-d3d11`), and live Liquid Glass HUD refraction.
- **Zero-Copy GPU Interop Benchmark (Mandatory after touching `peek-mpv/src/render_session.rs`, `peek-gpu` video surface, `vendor/iced_wgpu`, or `libmpv-2.dll`)**:
  `cargo run --release -p peek-spike -- --interop-bench`
  Verify `mpv_render_api_probe` returns `0` for `vo_libmpv`/`init`/`rc_create`/`rc_render`, and both Vulkan & DX12 report `all_pixels_ok: true` with `cpu_bytes_per_frame: 0`.
- **Playback Failure Triage**: Check `%LOCALAPPDATA%\PEeK\logs\playback_diagnostics.log` first (redacted). For deep mpv logs, run locally with `$env:PEEK_MPV_LOG='1'`, triage `%LOCALAPPDATA%\PEeK\logs\mpv_runtime.log`, and delete it afterward (raw `log-file` echoes `api_key=`).
- **Scroll & Overscroll Triage**: Run with `$env:PEEK_DEBUG_SCROLL='1'` to print `[scroll_wheel]`, `[scroll_draw]`, and `[overscroll_translate]` physics frames to stderr (silent by default).

## 4. Non-Playback Visual QA

- **Hard Safety Rule**: Never trigger video playback on `PEeK.exe`.
- Store capture scripts and PNGs strictly under `<Artifact Directory>/scratch/`.
- Delegate multi-frame or large-context PNG inspection to a read-only `research` subagent returning text-only verdicts.
- Note on synthetic input: Win32 `PostMessage` does not establish real mouse capture, so dock drag-to-scrub feel must be verified with unit tests plus a real mouse check by the user.
