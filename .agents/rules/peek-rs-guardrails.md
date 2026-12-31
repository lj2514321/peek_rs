---
trigger: always_on
description: >-
  PEeK Rust (peek-rs) rendering fidelity, iced_wgpu/WGSL invariants,
  libmpv Render API zero-copy GPU interop constraints, and workspace safety guardrails.
---

# PEeK Rust (`peek-rs`) Guardrails

## 1. Real Offscreen Optical Pipeline (`vendor/iced_wgpu`)

- **No Fake Stand-ins**: Keep `[patch.crates-io] iced_wgpu = { path = "vendor/iced_wgpu" }` (`scene_tex`, `snap_view`, `frozen_view`). Stock `iced_wgpu 0.14` swapchains only enable `RENDER_ATTACHMENT` (no `COPY_SRC`). Never substitute CPU fake strips/washes for `RealDockRefractPrimitive` or `RealDomeTransitionPrimitive`. If an engine limitation blocks an agreed effect, stop and present options before editing.
- **Keep `VULKAN_EXTERNAL_MEMORY_WIN32` Opt-in Enabled**: `vendor/iced_wgpu/src/window/compositor.rs` requests `wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32` when supported by the adapter so zero-copy D3D11 shared NT handles import into Vulkan `wgpu::Texture`.
- **Dedicated Uniform Buffer Slots & No Self-Refracting Containers**: Each `RealDockRefractPrimitive` instance drawn in a frame must bind its own uniform buffer slot (`bufs: [wgpu::Buffer; 12]` indexed by `slot: u8`, passing `is_light` into `opt[3]`)—never share one uniform buffer across multiple pills. Never wrap a `RealDockRefractPrimitive` in an outer `container` with a `BoxShadow` or uniform solid `Border` (causes own-shadow self-refraction into `snap_view` and masks the shader's diagonal specular hairline).
- **Detail Backdrop & Elastic Scroll / Hover Transforms**: Keep `DetailBackdropPrimitive` using `PREMULTIPLIED_ALPHA_BLENDING` with `C¹` feather to `alpha = 0.0` (eliminates Bento cut seams). Mount `OverscrollTranslate` **inside** `scrollable` (keeps scrollbar thumbs anchored while content rubber-bands). Use `PeekHoverCard`'s native `renderer.with_transformation` center scaling (`1.045×` / `0.965×`) so grid alignment and `AnchorCard` bounds never drift.
- **`iced_core 0.14` Gradient Angle**: `Linear::new(Radians(FRAC_PI_2))` is horizontal (left→right); vertical (top→bottom) is **`Radians(PI)`**.

## 2. Card Flight & Dock Choreography

- **Exact Anchor Rects (`AnchorCard`)**: Never estimate poster flight `origin` from cursor center (`cursor_pos - card_w/2`). Wrap every poster artwork slot in `AnchorCard` (`cursor_window - (cursor_content - bounds.position())`), save/restore `scroll_stack` across `OpenDetail`/`GoBack`, and pass `hidden_card` to every rail and `poster_grid` call site.
- **Radial Dome Wave & Dock Scrub**: Keep immediate-burst `easeOutCubic` (`1 - (1 - p)^3`) in the radial branch of `assets/shaders/liquid_dome_transition.wgsl` so the wave clears the flying poster without ghost duplicates. Enforce `>= 6px` drag threshold in `MotionState::update_dock_scrub` and guard duplicate `SwitchTab` emissions.

## 3. Bundled `libmpv-2.dll` & Zero-Copy In-App Player (`Page::Player`)

- **Actual Build Capabilities (`media_kit`, mpv `v0.36.0`, API `2.1`)**: Compiled with `-Dlua=disabled -Dvulkan=disabled -Dlibplacebo=disabled -Degl-angle=enabled`. Unsupported: `vo=gpu-next`, `osc=no`, `av://lavfi`. Exports all 6 `mpv_render_context_*` symbols.
- **In-App Texture Composition (No `wid` Child/Popup `HWND`)**: On Windows DWM + NVIDIA drivers, Vulkan `VkSwapchainKHR` ignores `WS_CLIPCHILDREN` over `WS_CHILD` flip-model surfaces, and external `HWND`s cannot host Liquid Glass HUD overlays. Always use `MpvRenderSession` (`vo=libmpv`, `ao=wasapi`, `hwdec=auto-copy`) + `VideoSurfacePrimitive`:
  - Primary: `WGL_NV_DX_interop2` local D3D11 texture (`MiscFlags=SHARED`/`0`, never `KEYEDMUTEX` on `wglDXRegisterObjectNV`) → GPU `CopyResource` → double-buffered `SHARED_NTHANDLE | SHARED_KEYEDMUTEX` handles (`0` CPU bytes/frame, ~0.7ms on GTX 1660).
  - Fallback: Explicit `TransportMode::SoftwareUpload` (`MPV_RENDER_API_TYPE_SW`), never silent—always surfaced in diagnostics & UI badge.
- **Orientation (`MPV_RENDER_PARAM_FLIP_Y = 0`)**: D3D11 treats GL memory row 0 as screen top; always pass `FLIP_Y = 0` when rendering to a D3D11-backed FBO (passing `1` flips video upside down).
- **Never Swallow Init Errors**: Never hide `MpvRenderSession::new` or `MpvRuntime::new` failures behind `.ok()`. Surface errors in `Page::Player`'s error card with retry controls.
- **Raw `mpv_runtime.log` Disabled by Default**: `log-file` echoes raw `loadfile` URLs including `api_key=`. Gate it strictly behind `PEEK_MPV_LOG=1` for local triage only.
- **Remote Stream Auth & Container**: Append `api_key=<token>` on remote `loadfile` URLs when absent (for redirects/HLS), strictly redacted from logs. Split comma-separated `Container` (`c.split(',').next()`) when building playback plans.

## 4. Safety, Privacy & Repo Boundaries

- **Frozen Reference**: Keep `f:\embyplayer` read-only as design/protocol reference.
- **No Automated Playback**: Never trigger video playback on `PEeK.exe` during automated checks (use `--smoke`, `--test-player` offline SMPTE bars, `peek-spike --interop-bench`, and non-playback browsing captures).
- **Secrets & Media Privacy**: Never log AccessTokens or URLs containing `api_key=` / `X-Emby-Token:`; never store plaintext tokens in SQLite; never quote explicit media titles from live server screenshots.
- **Git & Shell**: Never run `git commit`/`git push` unless asked. Never modify global proxy env or `~/.gitconfig`.
