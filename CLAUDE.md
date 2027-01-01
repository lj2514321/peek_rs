# CLAUDE.md

Engineering quick-reference for **`f:\peek-rs`** (Windows x64 native Rust Jellyfin/Emby desktop client).

- Architecture, benchmarks & roadmap: [docs/ROADMAP.md](docs/ROADMAP.md)
- Design tokens, Liquid Glass & motion specs: [DESIGN.md](DESIGN.md)
- Hard rendering, interop & privacy guardrails: [.agents/rules/peek-rs-guardrails.md](.agents/rules/peek-rs-guardrails.md)
- Build, interop-bench & non-playback QA runbook: [.agents/skills/peek-rs-verify/SKILL.md](.agents/skills/peek-rs-verify/SKILL.md)

## Commands (PowerShell)

Always prepend Cargo to `PATH` and clear stale shell proxies per invocation (never edit global env or `~/.gitconfig`):

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Remove-Item Env:HTTP_PROXY, Env:HTTPS_PROXY, Env:ALL_PROXY -ErrorAction SilentlyContinue
$env:NO_PROXY = '*'

# Full workspace tests (78/78; includes naga validation for all 7 WGSL shaders)
cargo test --workspace --no-fail-fast -- --nocapture

# Zero-copy GPU interop benchmark (GTX 1660 Vulkan & DX12 vs SW upload)
cargo run --release -p peek-spike -- --interop-bench

# Package Windows x64 portable bundle to f:\peek-rs\dist\PEeK-rs-x64\ (~50.62 MB)
pwsh -File f:\peek-rs\scripts\package_windows.ps1

# App smoke test & offline SMPTE player UI/refraction check (never triggers real playback)
f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --smoke
f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --test-player
# --test-player is seeded with fake episodes/chapters/tracks/buffer; PEEK_TEST_PLAYER_PANEL opens
# one state directly: diag (default) | rate | audio | subs | episodes | chapters | quality | hover | autohide
```

Diagnostics env flags (off by default):
- `WGPU_BACKEND=vulkan|dx12` — override cached GPU backend selection.
- `PEEK_DEBUG_SCROLL=1` — log `SmoothScrollWheel` / `OverscrollTranslate` physics frames to stderr.
- `PEEK_MPV_LOG=1` — enable raw `%LOCALAPPDATA%\PEeK\logs\mpv_runtime.log` (echoes `api_key=` URLs; delete after local triage).

## Workspace Map

| Path | Responsibility |
| :--- | :--- |
| `vendor/iced_wgpu/` | Thin local patch exposing offscreen `scene_tex` / `snap_view` / `frozen_view` and opt-in `VULKAN_EXTERNAL_MEMORY_WIN32` |
| `assets/shaders/` | `liquid_dock_refract.wgsl`, `liquid_dome_transition.wgsl`, `liquid_glass.wgsl` |
| `crates/peek-domain/` | Core models (`MediaItem`, `ServerProfile`, `PlaybackPlan`, `PlaybackSettings`, `AppThemePreset`) |
| `crates/peek-api/` | Jellyfin/Emby REST client, single-fire 401 expiry coordinator, multi-version & HDR playback plan resolver |
| `crates/peek-local/` | Safe local folder browsing (escape-guarded) and `.strm` resolver |
| `crates/peek-storage/` | SQLite WAL store, Windows Credential Manager tokens, read-only legacy JSON importer |
| `crates/peek-mpv/` | Dynamic `libmpv-2.dll` (`v0.36.0`, API `2.1`) loader, `MpvRenderSession` (`WGL_NV_DX_interop2` double-buffered zero-copy + `sw-upload` fallback), log redactor |
| `crates/peek-win32/` | Rounded window region (`SetWindowRgn`), native `IFileOpenDialog` picker, SMTC, per-PID WASAPI volume |
| `crates/peek-gpu/` | `AmbientBackdrop`, `DetailBackdropPrimitive` (premultiplied alpha `C¹` feather), `RealDockRefractPrimitive` (12 slots), `RealDomeTransitionPrimitive`, `VideoSurfacePrimitive` |
| `crates/peek-spike/` | Phase 0 perf/IME probe & M1 `--interop-bench` harness |
| `crates/peek-app/` | `iced` app (`main.rs`, `motion.rs`, `theme.rs`, `dock.rs`, `anchor_card.rs`, `icons.rs`, `image_cache.rs`, `local_library.rs`, `views/*`, `views/player/{hud,buttons,top_bar,island,panels}.rs`, `widgets/*`) |

## Non-Obvious Rules

- Keep `RealDockRefractPrimitive` at **12** uniform buffer slots (`0..12`, `is_light`), and **never** add outer `container` `BoxShadow` or solid uniform `Border` around glass capsules (prevents own-shadow self-refraction).
- Mount `OverscrollTranslate` **inside** `scrollable` (not outside) so scrollbar thumbs and clip rects stay anchored while content rubber-bands.
- Pass `MPV_RENDER_PARAM_FLIP_Y = 0` when rendering libmpv into a D3D11-backed FBO; never swallow `MpvRenderSession::new` / `MpvRuntime::new` errors with `.ok()`.
- Keep `f:\embyplayer` strictly read-only. Never trigger real video playback during automated QA, never log tokens or `api_key=` URLs, and never quote explicit media titles from live server screenshots.
- On `iced_core 0.14`, `Radians(FRAC_PI_2)` is horizontal and `Radians(PI)` is vertical; `iced::widget::float` paints above normal `stack!` siblings.
- `iced_wgpu` paints each layer as quads → text → custom primitives, so a refract-glass `Shader` swallows any quad drawn in the same layer. `stack!` avoids this by drawing children after the first in `with_layer`; use `widgets::backdrop::backdrop(glass, content)` when the glass must size to intrinsic content.
- `iced::widget::button::on_press` fires on *release*; window dragging (`Message::WindowDrag`) is therefore triggered on release too, and double-click detection uses `mouse_area::on_press` timestamps (`PlayerTopBarPressed`).
- The player HUD is `f:\embyplayer` `PlaybackControls` parity: sizes, breakpoints (`680 / 470 / 940` on window width), motion (`240 / 160 ms`, `3 s` auto-hide) and colours come from the original's Dart source, not from the mock-up prompts.

## Tests

`cargo test --workspace --no-fail-fast -- --nocapture` runs **78 / 78** unit & integration tests:
- `peek-api` (2): loopback HTTP discovery/auth/401 expiry, multi-version & HDR playback plan parsing.
- `peek-app` (59): dock magnification/scrub/clicks, `ScrollSpring` velocity/reversal/rubber-band/hover deferral, `AnchorCard` & quick-play isolation, floating rail arrow visibility/hit-testing, detail layout/flight landing, image cache/codecs/pruning, CJK truncation, Morandi placeholders, toast expiry, local draft picker, icon SVGs, fluid card hover (`Glide` never overshoots, `follow` trails the scale, lazy non-bouncing release, press sink/float, pointer momentum seed, velocity continuity across retargets), player HUD (`HudAnim` 240/160 ms curves & 3 s auto-hide, `cubic_bezier` solver, island breakpoints `680/470/940`, chapter index/ticks, `m:ss` time format, rate label, `PeekLiquidSlider` press/drag/release/hover messages, track detail/title strings).
- `peek-gpu` (4): 16-byte uniform alignment, 12-slot refract config, `naga` validation across all 7 WGSL shaders.
- `peek-local` (2), `peek-mpv` (5, incl. live `MpvRenderSession` GPU interop test pattern & `chapter-list` JSON), `peek-storage` (3, incl. Windows Credential Manager & legacy import), `peek-win32` (3).
