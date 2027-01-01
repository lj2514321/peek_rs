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
- **Fluid Card Hover (`Glide`) — Cards Only**: Card hover (poster / episode / person cards) runs on `Glide` (critically damped SmoothDamp: in `0.22s`, out `0.42s`, press sink `0.09s` / float `0.34s`, pointer-momentum seed capped below the critical-damping limit) with a trailing `follow` axis (`0.12s`). Never swap it back for an under-damped `SpringAxis` (bounce) or snap card fills on `Status::Hovered`: keep scale on `card_hover_t`, and shadow / stroke / title tint / quick-play / card fill on `card_follow_t`. Buttons, pills, medallions, dock, menus and sliders intentionally keep their existing hover behavior.
- **`iced::widget::float` Z-Order & Swapchain Texture Format**: Never use `iced::widget::float` for background or parallax layers behind `scrollable` (`float` paints above normal `stack!` siblings). Custom GPU textures (e.g. `DetailBackdropPrimitive`) must match swapchain sRGB/Unorm (`if format.is_srgb() { Rgba8UnormSrgb } else { Rgba8Unorm }`) and cache by `iced::advanced::image::Id`.
- **Crystal Glass Top-Bar Contrast Pairing**: When using crystal-clear glass (`tint 0.24–0.34`), pair top chrome with an adequate top scrim (`scrim_top_alpha ~ 0.64–0.68`) and translucent backing pills behind un-pilled text or thin SVG icons (`PEeK` brand pill, `top_medallion_btn`) so bright scrolled highlights never wash out chrome.
- **`iced_core 0.14` Gradient Angle**: `Linear::new(Radians(FRAC_PI_2))` is horizontal (left→right); vertical (top→bottom) is **`Radians(PI)`**.

## 2. Chrome Layout, Card Flight & Interactive Widgets

- **Exact Anchor Rects (`AnchorCard`)**: Never estimate poster flight `origin` from cursor center (`cursor_pos - card_w/2`). Wrap every poster artwork slot in `AnchorCard` (`cursor_window - (cursor_content - bounds.position())`), save/restore `scroll_stack` across `OpenDetail`/`GoBack`, and pass `hidden_card` to every rail and `poster_grid` call site.
- **Radial Dome Wave & Dock Scrub**: Keep immediate-burst `easeOutCubic` (`1 - (1 - p)^3`) in the radial branch of `assets/shaders/liquid_dome_transition.wgsl` so the wave clears the flying poster without ghost duplicates. Enforce `>= 6px` drag threshold in `MotionState::update_dock_scrub` and guard duplicate `SwitchTab` emissions.
- **Titlebar Drag, True Centering & Symmetric Retraction**: Bind OS `window::drag` to `mouse_area(...).on_press(Message::WindowDrag)` (`button::on_press` fires on release and breaks dragging). For centered top-bar search independent of unequal left/right chrome widths, layer `stack![drag_bg, row![left, Fill, right], container(center).width(Fill).align_x(Center)]`; for centered fixed-width floating islands inside a `Length::Fill` `column!`, set `.align_x(Alignment::Center)` on the `column!` itself. Keep `top_bar_retract` symmetric with the bottom dock during page/radial transitions.
- **Custom Widget & HUD Overlay Safety**: While dragging a thin slider track (`PeekLiquidSlider`), read `cursor.position()` (not `position_over(bounds)`) and reset drag/lens state on `window::Event::Unfocused`. Guard magnetic/normalized pointer divisions (`PeekHoverButton`) with `.max(1.0)` + `is_finite()` against zero-size `NaN` frames, and explicitly clamp trig animation endpoints (`t <= 0.0 || t >= 1.0 => 0.0`, since `f32::consts::PI.sin() != 0.0`). Wrap variable-height HUD popovers in `scrollable(...).height(Length::Shrink)` + `.max_height(...)`, wrap blocking loading overlays in `opaque(...)` to prevent click-through to video hit areas, and unmount fading HUD overlays below `t < 0.12`.
- **Pixel-Budget HUD Truncation & Cover LRU Pinning**: Inside fixed-width HUD pills, size monospace badges explicitly (`Length::Fixed(badge_w)` + `Wrapping::None`) and truncate titles by pixel budget (`truncate_for_width` + `Wrapping::None` + `.clip(true)`) instead of character count. Pin all cover keys referenced by currently loaded views (`pinned_image_keys()`) during `ImageCache` LRU eviction so visible cards never flash back to `NO COVER`.
- **Unit-Test `Shell` Isolation for `Stack`**: `iced::widget::Stack::update` iterates children in `.rev()` order and stops once `shell.is_event_captured()`. Always pass a fresh `Shell::new(&mut msgs)` per synthetic event (`ButtonPressed`, `ButtonReleased`) in widget unit tests—reusing a captured `Shell` silently drops `ButtonReleased`.

## 3. Bundled `libmpv-2.dll` & Zero-Copy In-App Player (`Page::Player`)

- **Actual Build Capabilities (`media_kit`, mpv `v0.36.0`, API `2.1`)**: Compiled with `-Dlua=disabled -Dvulkan=disabled -Dlibplacebo=disabled -Degl-angle=enabled`. Unsupported: `vo=gpu-next`, `osc=no`, `av://lavfi`. Exports all 6 `mpv_render_context_*` symbols.
- **In-App Texture Composition (No `wid` Child/Popup `HWND`)**: On Windows DWM + NVIDIA drivers, Vulkan `VkSwapchainKHR` ignores `WS_CLIPCHILDREN` over `WS_CHILD` flip-model surfaces, and external `HWND`s cannot host Liquid Glass HUD overlays. Always use `MpvRenderSession` (`vo=libmpv`, `ao=wasapi`, `hwdec=auto-copy`) + `VideoSurfacePrimitive`:
  - Primary: `WGL_NV_DX_interop2` local D3D11 texture (`MiscFlags=SHARED`/`0`, never `KEYEDMUTEX` on `wglDXRegisterObjectNV`) → GPU `CopyResource` → double-buffered `SHARED_NTHANDLE | SHARED_KEYEDMUTEX` handles (`0` CPU bytes/frame, ~0.7ms on GTX 1660).
  - Fallback: Explicit `TransportMode::SoftwareUpload` (`MPV_RENDER_API_TYPE_SW`), never silent—always surfaced in diagnostics & UI badge (amber `软件上传（回退）` top-bar pill shown **only** in fallback; the zero-copy path carries no transport badge).
- **Layer Order for Refract Glass (`iced_wgpu` draw order)**: Every layer paints quads → text → custom primitives, so a `RealDockRefractPrimitive` swallows any quad (button fills, slider tracks) drawn in the same layer. `stack!` already isolates children after the first via `with_layer`; when the glass must size to intrinsic content use `widgets::backdrop::backdrop(glass, content)` instead of stacking quads beside a bare `Shader`.
- **Orientation (`MPV_RENDER_PARAM_FLIP_Y = 0`)**: D3D11 treats GL memory row 0 as screen top; always pass `FLIP_Y = 0` when rendering to a D3D11-backed FBO (passing `1` flips video upside down).
- **Never Swallow Init Errors**: Never hide `MpvRenderSession::new` or `MpvRuntime::new` failures behind `.ok()`. Surface errors in `Page::Player`'s error card with retry controls.
- **Raw `mpv_runtime.log` Disabled by Default**: `log-file` echoes raw `loadfile` URLs including `api_key=`. Gate it strictly behind `PEEK_MPV_LOG=1` for local triage only.
- **Remote Stream Auth & Container**: Append `api_key=<token>` on remote `loadfile` URLs when absent (for redirects/HLS), strictly redacted from logs. Split comma-separated `Container` (`c.split(',').next()`) when building playback plans.

## 4. Safety, Privacy & Repo Boundaries

- **Frozen Reference**: Keep `f:\embyplayer` read-only as design/protocol reference.
- **Demo-First for Visual/Palette/Motion Proposals**: When offering new color palettes, page layouts, or motion options, deliver a compact interactive HTML comparison demo for user confirmation before editing Rust views.
- **No Automated Playback**: Never trigger video playback on `PEeK.exe` during automated checks (use `--smoke`, `--test-player` offline SMPTE bars, `peek-spike --interop-bench`, and non-playback browsing captures).
- **Secrets & Media Privacy**: Never log AccessTokens or URLs containing `api_key=` / `X-Emby-Token:`; never store plaintext tokens in SQLite; never quote explicit media titles from live server screenshots.
- **Git & Shell**: Never run `git commit`/`git push` unless asked. Never modify global proxy env or `~/.gitconfig`.
