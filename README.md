# PEeK (Rust + `iced_wgpu`)

Windows x64 原生 Rust 重构版 Jellyfin / Emby 桌面客户端。

- 架构、实测数据与 v2 规划见 [docs/ROADMAP.md](docs/ROADMAP.md)
- 设计系统、配色令牌与动效物理规范见 [DESIGN.md](DESIGN.md)
- 工程速查与模块说明见 [CLAUDE.md](CLAUDE.md)
- v0.1.7 更新与验证记录见 [版本说明](docs/releases/v0.1.7.md)
- 项目约束与防踩坑规则见 [.agents/rules/peek-rs-guardrails.md](.agents/rules/peek-rs-guardrails.md)
- 构建、零拷贝互通基准与无播放 QA 手册见 [.agents/skills/peek-rs-verify/SKILL.md](.agents/skills/peek-rs-verify/SKILL.md)

## 核心特性

- **原生 GPU 渲染**：`iced 0.14.0`（本地 patch `vendor/iced_wgpu`）+ `wgpu 27.0.1` + WGSL 着色器，默认 **Vulkan**，不可用时自动回退 **DX12**。
- **M3 莫兰迪主题与 12 槽清透液态玻璃**：默认 **M3 · 浅雾鼠尾草**（亮色），附带 M1 香槟雾蓝灰 / M2 燕麦陶土暗场预设；基于真实离屏 `scene_tex` / `snap_view` / `frozen_view` 的 `9` 点双环内柔焦与自适应边缘轮廓折射（底栏、顶栏、播放器 HUD 与悬浮滑轨按钮共享 12 槽独立 uniform buffer）。
- **Magic UI 浮岛底栏与连续弹性动效**：`direction="middle"` 居中破框放大底栏（滑动凸面水滴透镜 + `>= 6px` 拖拽切页）、`240Hz` 子步进速度连续弹簧滚动 + 阻尼橡皮筋越界回弹（`SmoothScrollArea` / `OverscrollTranslate`）、`PeekHoverCard` 中心锚点悬停缩放（`1.045×`）、悬停显现的滑轨边缘悬浮液态玻璃按钮，以及 `AnchorCard` + 径向穹顶波精确飞出/飞回动效。
- **影院级媒体详情页**：`DetailBackdropPrimitive` GPU 预乘 Alpha `C¹` 平滑羽化剧照背景（`0.35×` 视差）、多版本源切换与 HDR 标签解析、16:9 剧集选集轨、3:2 Bento、章节速跳条与 1:1 演职员轨。
- **零拷贝应用内播放器 (`Page::Player`)**：`libmpv` Render API (`vo=libmpv`) → `WGL_NV_DX_interop2` → D3D11 双缓冲 NT 共享句柄 → `wgpu::Texture`（显式 `sw-upload` 回退），Liquid Glass 控制条直接浮在视频上实时折射画面，支持 `2.5s` 自动渐隐、真全屏、音轨/字幕/倍速/切集与完整快捷键。
- **安全存储**：SQLite (WAL) 存配置与缓存，Windows Credential Manager 存会话凭据，默认关闭含原始 URL 的 `mpv_runtime.log`。
- **搜索与媒体库动效**：搜索框果冻回弹、搜索面板扭曲展开、首次可见卡片错峰入场和封面淡入；媒体库采用仅纵向的曲面透视（弧度 13%、上下吸附 2%、牵引距离 70px），缓存先展示并后台刷新，恢复筛选、排序和滚动位置。

## 当前验证基线

- **工作区测试**：162 项通过，2 项忽略，0 项失败，包含 WGSL `naga` 校验。
- **便携包体积**：约 `51.89 MiB`，包含 `PEeK.exe`、`libmpv-2.dll`、第三方声明与使用说明。
- **启动与画面**：Vulkan / DX12 启动检查通过；深浅主题在 1280×800、1880×960、720×520 下完成非播放浏览和连续帧检查。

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
- 配置、封面缓存和日志默认集中到 `PEeK.exe` 旁的 `Data`。首次启动会复制旧配置数据库，封面缓存按需重建。
- 程序目录不可写时使用 `%LOCALAPPDATA%\PEeK`。登录凭据由 Windows 凭据管理器保存。
- 设置 `PEEK_MPV_LOG=1` 可在数据目录生成 `logs\mpv_runtime.log`。该日志含请求 URL，排查后请删除。
