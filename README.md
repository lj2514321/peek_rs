# PEeK (Rust + `iced_wgpu`)

Windows x64 原生 Rust 重构版 Jellyfin / Emby 桌面客户端。

- 架构、实测数据与 v2 规划见 [docs/ROADMAP.md](docs/ROADMAP.md)
- 设计系统、配色令牌与动效物理规范见 [DESIGN.md](DESIGN.md)
- 工程速查与模块说明见 [CLAUDE.md](CLAUDE.md)
- 项目约束与防踩坑规则见 [.agents/rules/peek-rs-guardrails.md](.agents/rules/peek-rs-guardrails.md)
- 构建、零拷贝互通基准与无播放 QA 手册见 [.agents/skills/peek-rs-verify/SKILL.md](.agents/skills/peek-rs-verify/SKILL.md)

## 核心特性

- **原生 GPU 渲染**：`iced 0.14.0`（本地 patch `vendor/iced_wgpu`）+ `wgpu 27.0.1` + WGSL 着色器，默认 **Vulkan**，不可用时自动回退 **DX12**。
- **M3 莫兰迪主题与 12 槽清透液态玻璃**：默认 **M3 · 浅雾鼠尾草**（亮色），附带 M1 香槟雾蓝灰 / M2 燕麦陶土暗场预设；基于真实离屏 `scene_tex` / `snap_view` / `frozen_view` 的 `9` 点双环内柔焦与自适应边缘轮廓折射（底栏、顶栏、播放器 HUD 与悬浮滑轨按钮共享 12 槽独立 uniform buffer）。
- **Magic UI 浮岛底栏与连续弹性动效**：`direction="middle"` 居中破框放大底栏（滑动凸面水滴透镜 + `>= 6px` 拖拽切页）、`240Hz` 子步进速度连续弹簧滚动 + 阻尼橡皮筋越界回弹（`SmoothScrollArea` / `OverscrollTranslate`）、`PeekHoverCard` 中心锚点悬停缩放（`1.045×`）、悬停显现的滑轨边缘悬浮液态玻璃按钮，以及 `AnchorCard` + 径向穹顶波精确飞出/飞回动效。
- **影院级媒体详情页**：`DetailBackdropPrimitive` GPU 预乘 Alpha `C¹` 平滑羽化剧照背景（`0.35×` 视差）、多版本源切换与 HDR 标签解析、16:9 剧集选集轨、3:2 Bento、章节速跳条与 1:1 演职员轨。
- **零拷贝应用内播放器 (`Page::Player`)**：`libmpv` Render API (`vo=libmpv`) → `WGL_NV_DX_interop2` → D3D11 双缓冲 NT 共享句柄 → `wgpu::Texture`（显式 `sw-upload` 回退），Liquid Glass 控制条直接浮在视频上实时折射画面，支持 `2.5s` 自动渐隐、真全屏、音轨/字幕/倍速/切集与完整快捷键。
- **安全存储**：SQLite (WAL) 存配置与缓存，Windows Credential Manager 存会话凭据，默认关闭含原始 URL 的 `mpv_runtime.log`。

## 当前验证基线

- **单元测试**：`48 / 48` 通过，`0` 编译警告（含全部 7 个 WGSL 着色器 `naga` 校验）。
- **便携包体积**：`50.62 MB`（`PEeK.exe` 19.40 MB + `libmpv-2.dll` 28.39 MB + `THIRD_PARTY_NOTICES.txt` 2.83 MB）。
- **启动冒烟**：Vulkan `NVIDIA GeForce GTX 1660`，`boot_ms: ~12–14 ms`，`ws_mb: 13.1 MB / priv_mb: 3.0 MB`。

## 开发与打包命令（PowerShell）

如 Shell 中未将 Cargo 加入 `PATH` 或存在失效代理变量，在当前命令会话内设置：

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Remove-Item Env:HTTP_PROXY, Env:HTTPS_PROXY, Env:ALL_PROXY -ErrorAction SilentlyContinue
$env:NO_PROXY = '*'
```

常用命令：

```powershell
# 运行全工作区测试（含 WGSL naga 校验与 MpvRenderSession 零拷贝测试）
cargo test --workspace --no-fail-fast -- --nocapture

# 运行零拷贝 GPU 互通基准（GTX 1660 Vulkan & DX12 vs SW 直传）
cargo run --release -p peek-spike -- --interop-bench

# 打包便携版到 f:\peek-rs\dist\PEeK-rs-x64\（外部构建可通过 -LibMpvPath 指定 libmpv-2.dll 路径）
pwsh -File f:\peek-rs\scripts\package_windows.ps1

# 启动冒烟校验
f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --smoke

# 离线播放页 UI/折射验证（SMPTE 色带，不触发真实媒体播放）
f:\peek-rs\dist\PEeK-rs-x64\PEeK.exe --test-player
```

## 环境变量与日志路径

- `WGPU_BACKEND=vulkan` / `dx12`：强制覆盖默认 GPU 后端。
- `PEEK_DEBUG_SCROLL=1`：在 stderr 输出连续弹簧滚动与 `OverscrollTranslate` 调试帧日志（默认静默）。
- `PEEK_MPV_LOG=1`：按需开启原始 `%LOCALAPPDATA%\PEeK\logs\mpv_runtime.log`（排查后请删除，因 mpv 原生日志会包含请求 URL）。
- 数据与日志目录：
  - SQLite：`%LOCALAPPDATA%\PEeK\peek_rs.sqlite`
  - 后端探测缓存：`%LOCALAPPDATA%\PEeK\gpu_backend_cache.txt`
  - 脱敏播放诊断日志：`%LOCALAPPDATA%\PEeK\logs\playback_diagnostics.log`
