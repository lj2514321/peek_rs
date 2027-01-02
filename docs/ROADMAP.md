# PEeK Rust (`peek-rs`) Architecture & Refactor Roadmap

将原 Windows 优先的 Flutter Jellyfin/Emby 客户端（`f:\embyplayer`，**只读参考**）重构为纯 Windows x64、高性能、原生 GPU 合成的 Rust 桌面客户端。

---

## 1. 锁定架构决策

| 维度 | 决策 |
| :--- | :--- |
| 目标平台 | 纯 **Windows x64**（专注单一平台，移除跨端妥协） |
| UI / 渲染栈 | **Rust + `iced 0.14.0`（本地 patch `vendor/iced_wgpu`）+ `wgpu 27.0.1` + WGSL** |
| GPU 后端策略 | **Vulkan 默认，DX12 自动回退**（结果缓存到数据目录下的 `gpu_backend_cache.txt`，支持 `WGPU_BACKEND=vulkan\|dx12` 覆盖） |
| 真实光学管线 | `vendor/iced_wgpu/src/peek_backdrop.rs` 提供离屏 `scene_tex` / `snap_view` / `frozen_view`，驱动实时 `uBackdrop` 折射与双纹理 2B 液态穹顶转场（**零 CPU 伪造替身**） |
| 播放器内核 | 随包 `libmpv-2.dll`（`media_kit`，mpv `v0.36.0`，API `2.1`；编译禁用了 `lua`/`vulkan`/`libplacebo`，启用了 `d3d11`/`gl`/`gl-dxinterop`/`egl-angle`/`wasapi`） |
| 视频合成管线 | **`mpv_render_context` (`vo=libmpv`, `ao=wasapi`, `hwdec=auto-copy`) → `WGL_NV_DX_interop2` 本地 D3D11 纹理 → GPU `CopyResource` → 双缓冲 NT 共享句柄 → `wgpu::Texture`**（`FLIP_Y = 0`），显式 `sw-upload` 回退档位 |
| v1 功能边界 | `servers`/`auth`、`home`、`library`、`search`、`favorites`、`people`、`details`、`player`（沉浸式）、`settings`、`local_library` & `.strm` |
| 暂缓 / 裁剪 | `danmaku`、`download`、`dedupe`、`scrobble`、`analytics`、`desktop_multi_window` |
| 本地存储与凭据 | 默认使用程序旁的 `Data`，目录不可写时使用 `%LOCALAPPDATA%\PEeK`。设置存于 SQLite，令牌存于 Windows 凭据管理器。 |
| Windows 原生桥接 | `windows = "0.58"`（`SMTC`、`WASAPI` 按进程 PID 音量控制） |

---

## 2. 工作区结构

```text
f:\peek-rs
├── assets/icons/            # 窗口、任务栏与安装包图标
├── assets/shaders/          # 液态玻璃、海报叠放、加载动画等 WGSL 着色器
├── vendor/iced_wgpu/        # 极薄本地 patch：离屏 scene_tex 捕获 + 按需开启 VULKAN_EXTERNAL_MEMORY_WIN32
├── crates/
│   ├── peek-domain/         # 领域模型（MediaItem, ServerProfile, PlaybackPlan, PlaybackSettings 等）
│   ├── peek-api/            # Jellyfin / Emby REST 客户端、401 单次失效协调器、播放计划解析
│   ├── peek-local/          # 本地媒体库目录浏览（防路径逃逸）与 .strm 解析
│   ├── peek-storage/        # SQLite (WAL)、Windows 凭据管理器、旧版 JSON 只读导入器
│   ├── peek-mpv/            # libmpv-2.dll 动态加载、MpvRenderSession 双缓冲零拷贝、日志脱敏
│   ├── peek-win32/          # 窗体圆角裁剪、原生文件夹选择器、SMTC 与按进程 WASAPI 音量控制
│   ├── peek-gpu/            # AmbientBackdrop, RealDockRefract, RealDomeTransition, VideoSurface
│   ├── peek-spike/          # Phase 0 性能/IME 探针 与 M1 零拷贝 GPU 互通基准（--interop-bench）
│   └── peek-app/            # iced 入口与视图、每日推荐、动效、图片缓存和更新器
├── CLAUDE.md                # 工程速查、模块地图与非显然规则
├── DESIGN.md                # 设计令牌、液态玻璃光学规格与动效物理规范
├── docs/ROADMAP.md          # 架构、实测基线与迭代路线
├── .github/workflows/windows-release.yml
├── scripts/package_windows.ps1        # Windows x64 便携目录
├── scripts/peek_installer.iss          # Inno Setup 安装包
├── scripts/apply_portable_update.ps1  # 编译时嵌入，应用退出后替换文件
└── .agents/                 # 项目级规则与构建验证 Runbook
```

---

## 3. 已完成阶段（Phase 0–6 & 播放器 M1–M4）

### Phase 0–5：基础架构与核心业务闭环
- **Phase 0**：Spike 验证 `iced_wgpu` + WGSL + 中文 IME + `libmpv-2.dll` 动态加载。
- **Phase 1**：`peek-domain`、`peek-api`（实测 HTTP 探测/登录/条目/401 单次过期）、`peek-storage`（WAL SQLite + 凭据管理器 + 真实旧配置导入测试）。
- **Phase 2**：Vulkan 默认 + DX12 自动回退与探测缓存。
- **Phase 3**：`libmpv-2.dll` 动态封装 + `SMTC` + `WASAPI` + 音轨/字幕/倍速/进度上报。
- **Phase 4–5**：`Home` / `Library` / `Search` / `Favorites` / `Actors` / `PersonWorks` / `Detail` / `Local` & `.strm` / `Settings` 全部页面与 SHA-256 图片磁盘/LRU 缓存。

### Phase 6：真实光学 UI/UX、M3 莫兰迪主题与全局视觉统一
- 对齐 `f:\embyplayer\DESIGN.md`：默认采用 **M3 · 莫兰迪浅雾鼠尾草**（亮色），保留 **M1 雾蓝灰** 与 **M2 燕麦陶土** 暗场预设；播放器页面保持沉浸暗场。
- 媒体库对齐原版精简四段式工具栏（`排序` 下拉菜单 → `筛选` 弹窗 → `宽松/标准/紧凑` 密度 → `选择` 批量栏），首页加载后默认选中首个库并显示路径面包屑。
- 底栏改造为 **Magic UI `<Dock direction="middle">` 风格**：固定外层 `stage_height`（`68px` / 紧凑 `58px`）+ 居中真实折射玻璃胶囊 `bar_height`（`58px` / 紧凑 `50px`）；6 槽圆形图标徽章（`首页 / 媒体库 / 收藏 / 演员 | 本地 / 设置`）无钳制放大（`42→64px` / 紧凑 `36→54px`），对称突破玻璃栏上下沿；采用余弦钟形距离衰减与自适应子步积分硬弹簧（`ω=38.73, ζ=1.55`），支持 `40ms` 延迟磨砂提示条、圆底外激活条自动淡出，以及 `>= 6px` 拖拽划动切页（Y 轴漂移时保持横向放大）。
- **顶栏玻璃统一与品牌衬底**：顶栏胶囊与底栏共享 12 槽清透水晶折射（移除外层实线框与自折射阴影，玻璃 `tint 0.30–0.34`）；滚动时 `PEeK` 品牌使用磨砂胶囊衬底（左 `8px` / 右 `15px`）避免与 Hero 文字冲突；快捷键与窗口按钮采用 `30×30` 对比度增强圆形微徽章并配 `40ms` 下方磨砂 Tooltip，关闭按钮悬停采用通透玫瑰红底保持高对比。
- **影院画廊海报卡与动态横轨**：悬停触发 `PeekHoverCard` 中心锚点弹簧缩放（`1.045×` / 按压 `0.965×`），同步浮起外阴影、强调色描边与右下角 `36×36` 磨砂快捷播放圆钮淡入（保持 `AnchorCard` 精确飞出锚点）；新增 CJK/ASCII 宽度感知单行截断 `truncate_for_width`；缺封面采用 FNV-1a 哈希 6 组莫兰迪对角渐变占位卡 + 磨砂首字圆徽；横向片架移除标题栏箭头，统一改为悬停滑轨淡入的边缘 `42×42`（章节条 `36×36`）悬浮液态玻璃圆钮与双侧动态羽化；加载态接入低频呼吸莫兰迪骨架屏（仅 `is_loading_view()` 时驱动 `33ms` 帧）。
- **媒体详情页影院级重构**：剧照背景采用 `DetailBackdropPrimitive` GPU 预乘 Alpha `C¹` 平滑羽化至 `0.0` + `0.35×` 视差（根除与 Bento 卡片的横向硬截断缝）、无框 Hero（严格锁定 `poster_rect` 飞入坐标、自适应字号、标语竖条、类型胶囊、续播进度条、`继续/从头播放` 与 `44×44` 圆形收藏/已看微徽章）、16:9 横向剧集选集轨（含分季切换与续播条）、3:2「可展开简介+可点击标签 / 媒体规格档案+多版本切换（联动 `resolve_playback_plan_for_source` 与 HDR 识别）」Bento、横向章节速跳条与 1:1 真实头像演职员轨。
- 本地 patch `vendor/iced_wgpu` 开放真实离屏 `scene_tex` / `snap_view` / `frozen_view`，彻底移除早期 CPU 伪造光带/渐变替身。
- **12 槽独立 uniform buffer**（`RealDockRefractPrimitive`，含 `is_light` 模式）覆盖底栏、顶栏、播放器 HUD 与最多 3 组交叉淡入的悬浮滑轨按钮，避免多胶囊串扰。
- 新增 `AnchorCard` 组件读取嵌套 `scrollable` 下的真实像素坐标与点击偏移，配合 `scroll_stack` 保存/恢复与径向 `easeOutCubic` 穹顶波，实现 **0–1px 精确飞出/飞回**且零重影残影。

### 播放器重构 M1–M4（根治 `WS_CHILD` / `WS_POPUP` 遮挡与控制栏失效）
- **问题根因**：
  1. 早期代码硬编码了随包 `libmpv-2.dll` 不支持的 `vo=gpu-next`（且用 `.ok()` 吞了初始化错误）。
  2. 改为 `vo=gpu` + `d3d11` 后解码正常，但 Windows DWM + NVIDIA 驱动下 Vulkan `VkSwapchainKHR` 忽略 `WS_CLIPCHILDREN`，盖住了 `WS_CHILD` 视频层；而 `owned WS_POPUP` 方案仍无法让 Liquid Glass HUD 浮在视频上。
- **M1 · 零拷贝 GPU 互通 Spike**（`peek-spike --interop-bench`，GTX 1660，`1920×1080`，60 帧）：

| 传输模式 | 后端 | 像素校验 | `p50` | `p95` | CPU 拷贝/帧 |
| :--- | :--- | :---: | :---: | :---: | :---: |
| **`WGL_NV_DX_interop2` → D3D11 → NT 共享句柄** | Vulkan (`VK_KHR_external_memory_win32`) | **0 误差匹配** | **`0.77 ms`** | `1.97 ms` | **`0 B`** |
| `SW` CPU 直传 (`queue.write_texture`) | Vulkan | — | `2.81 ms` | `3.59 ms` | `8,294,400 B` |
| **`WGL_NV_DX_interop2` → D3D11 → `OpenSharedHandle`** | DX12 | **0 误差匹配** | **`0.70 ms`** | `1.02 ms` | **`0 B`** |
| `SW` CPU 直传 (`queue.write_texture`) | DX12 | — | `2.48 ms` | `3.08 ms` | `8,294,400 B` |

- **M2 · `MpvRenderSession` 重构**：双缓冲 `GpuInteropD3d11` + 显式 `SoftwareUpload` 回退 + **`MPV_RENDER_PARAM_FLIP_Y = 0`** + 默认关闭含原始 `api_key` 的 `mpv_runtime.log`（仅 `PEEK_MPV_LOG=1` 开启）。
- **M3 · 沉浸式 `Page::Player` + Liquid Glass HUD**：
  - 视频层直接渲染在 `scene_tex` 底层，顶/底玻璃条真实折射实时视频像素；
  - `2.5s` 自动渐隐、移动/按键唤醒；聚光金进度条/音量条（支持拖拽预览）、静音、倍速、音轨/字幕弹窗、剧集上/下集、诊断卡（显示 `interop-d3d11` / `sw-upload` 与后端）、错误重试卡；
  - 完整快捷键（`Space`、`←/→` ±10s、`Shift+←/→` ±30s、`↑/↓` 音量 ±5%、`M` 静音、`F`/`F11`/双击全屏、单击暂停/播放、滚轮调音量、`Esc` 退出全屏或停止返回）；
  - 新增 `--test-player` 离线 SMPTE 色带验证模式（不触发真实媒体播放）。
- **M4 · 真机回归与清理**：用户实机确认播放、HUD、全屏与退出全部正常；删除遗留 `crates/peek-win32/src/video_host.rs`，同步更新项目规则与验证 Skill。

---

## 4. 初版基线对比（历史实测）

| 指标 | 原 Flutter (`f:\embyplayer`) | 新 Rust (`f:\peek-rs`) |
| :--- | :---: | :---: |
| Windows Release 目录体积 | `85.2 MB` | **`50.62 MB`**（`PEeK.exe` 19.40 MB + `libmpv-2.dll` 28.39 MB + notices 2.83 MB） |
| 浏览态内存（Idle/Real posters） | `217.7 MB WS / 343.6 MB Private` | `~208–211 MB WS / ~283–288 MB Private`（`--smoke` 启动 `13.1 MB WS / 3.0 MB Private`，`14.14 ms`） |
| 自动化测试 | — | **`48 / 48` 通过，0 警告**（含 12 槽位液态玻璃、`ScrollSpring` 速度连续/反向重锚/阻尼越界回弹/滚动防抖延迟悬停、悬浮滑轨玻璃箭头隐显与点击隔离、多版本播放与 HDR 解析、详情飞入对齐、硬弹簧掉帧稳定性与快捷播放隔离） |

---

## 5. 安全与隐私红线

- 绝不将 AccessToken 写入 SQLite 明文；统一存入 Windows Credential Manager。
- 诊断日志 `playback_diagnostics.log` 严格经过 `redact_sensitive` 脱敏，禁止记录完整含 `api_key=` / `X-Emby-Token:` 的 URL。
- 原始 `mpv_runtime.log` 默认禁用，仅排障时显式设置 `PEEK_MPV_LOG=1` 开启并在事后清理。
- 自动化验证**严禁触发真实媒体播放**（仅使用 `--smoke`、`--test-player`、`peek-spike --interop-bench` 及非播放浏览截图）。

---

## 6. v2 迭代进度

### 全应用动效覆盖

- [ ] 按[全应用动效覆盖计划](MOTION_PLAN.md)分五轮补齐局部交互、导航返回、内容列表、播放器界面和全局收尾。v0.1.6 交付第一轮，已接入设置分类、高级选项、开关、菜单、弹窗与提示的进退，并补齐中断、退场输入隔离和 Quick Connect 请求代数回归。已有底栏、卡片、详情飞入和 HUD 动效保持，后续继续导航、列表、播放器与全局收尾。

### 首页与媒体库

- [x] 每日推荐按服务器账号和本地日期保存最多 5 项，过滤重复和正在续播的影片。同日重启恢复顺序，跨日重新选取，手动「换一批」优先展示新内容。
- [x] 首页面板保留 `188 × 282` 主海报，点击两侧露出的海报可前后切换。切换过程中保留旧图，详情从当前主海报的位置展开。
- [x] 换批时预载主海报和两张相邻海报，当前批次和待展示批次都受内存缓存保护。等待上限为 5 秒。主图就绪后允许侧图迟到，主图下载失败或超时则保留原批次和已保存的顺序。无封面条目使用静态占位图。
- [x] 卡片网格按可用宽度分配列宽，首选宽度可在 116 至 260 逻辑像素间调整。窄窗口使用紧凑顶栏，应用图标与顶栏品牌标识已更新。
- [x] 海报、剧集和人物卡片使用 `Glide` 控制悬停和按压，阴影、描边与快捷播放按钮跟随缩放过渡。

### Windows 发布与应用内更新

- [x] [Windows 工作流](../.github/workflows/windows-release.yml) 在主分支构建，推送版本标签或手动指定发布标签时创建 GitHub Release。产物包括 `PEeK-<tag>-windows-x64-portable.zip`、`PEeK-<tag>-windows-x64-setup.exe` 和 `SHA256SUMS.txt`。
- [x] v0.1.1 起，Release 常规启动隐藏控制台。应用支持自动和手动检查、跳过版本、系统代理和可选下载镜像，按安装类型选择对应文件并校验 SHA-256。
- [x] 下载和校验期间都可取消。先处理取消请求后，即使校验结果已排队，也会清理临时包并返回可重试状态。
- [x] 便携更新逐文件备份。复制或启动命令报错时按逆序恢复，保留用户数据。若恢复不完整，保留备份并写入数据目录下的 `logs\apply_update.log`。尚未覆盖断电或更新进程被强制终止时的恢复。
- [ ] MSIX 打包和分发。当前安装版使用 Inno Setup。

### 验证

v0.1.6 使用 `cargo test --locked --offline --workspace --no-fail-fast -- --include-ignored --skip live_github_release_check_download_and_sha256_verify` 通过 146 项，包含离线 GPU 像素回归和 Windows 凭据测试，单独跳过在线 GitHub 下载测试。GPU 像素回归在 Vulkan 和 DX12 上通过，验证会话切换时重复帧号仍能更新画面、清屏为纯黑以及重新打开后的正确像素。离线测试还覆盖动效中断与反向、退场点击隔离、菜单键盘操作、Quick Connect 取消与迟到回调、提示到期、海报迟到和超时、更新取消和回滚、STRM 优先 GET 及播放地址回退、数据目录选择与旧数据库迁移、设置页 5 分类布局与折叠状态，以及播放器关闭后的资源释放和迟到请求隔离。

v0.1.7 补齐搜索框果冻回弹、搜索面板扭曲展开、关闭前隐藏原生窗口、卡片首次可见错峰入场、媒体库快照与浏览状态恢复，以及 13% / 2% / 70px 的原生纵向曲面透视。工作区测试 162 项通过、2 项忽略，Vulkan / DX12 与深浅主题的宽窄窗口非播放验证通过，详见 [版本说明](releases/v0.1.7.md)。

v0.1.8 实施播放器加载耗时优化（P0/P1/P2）：保留 `MediaSourceInfo` 直放字段并补全列表接口 `MediaSources,Path`；原画直放 STRM 优先走 `cached_http_direct` / `detail_http_direct` 绕过慢速 `PlaybackInfo`，并消除超时后的 `GET+POST` 50s 双重级联；`MpvRenderSession::new_with_size` 移入 `spawn_blocking` 并行初始化并按已知分辨率建面；清理无效 `osc=no`、补充经验证的 `libmpv` 缓存与重连选项及三段耗时诊断日志。工作区测试 169 项通过、2 项忽略，Vulkan / DX12 零拷贝基准与 Release 冒烟通过，详见 [版本说明](releases/v0.1.8.md)。

### 窗口、视觉与播放器

- [x] 退出播放器时释放 libmpv 会话、渲染线程与音频会话引用，立即清空应用持有的视频快照和播放状态。再次打开或切换媒体使用新的会话，关闭或替换前发起的取流结果无法重新打开播放器。视频表面使用跨会话唯一的 generation，软件上传缓存同时检查 generation 与帧号，清屏帧不再被视为首个视频帧。
- [x] 普通窗口按 DPI 缩放 28 逻辑像素圆角，通过 `SetWindowRgn` 裁剪窗体并绘制 1 像素细描边。最大化、系统贴靠和播放器全屏时使用直角。
- [x] `AnchorCard` 在打开详情时读取实际海报边界，覆盖图片、标题、评分行和内边距。首页推荐位和各片架独立定位，返回时恢复片架横向滚动位置。
- [x] 本地媒体库接入 Windows `IFileOpenDialog` 文件夹选择器，自动建议名称，保留手填路径与自定义名称。点击「添加目录」后才保存。
- [x] 设置页重构为两级导航：宽屏（≥ 920px）左侧 5 分类侧栏（外观 / 播放 / 账户与来源 / 存储与性能 / 更新与关于）配右侧统一双列设置行；窄窗（720×560）自动切换为顶部横向分类条。枚举项统一为等宽下拉框（含细线 SVG 箭头与风格化菜单），主题选择保留色块预览，布尔项使用独立开关，高级选项默认折叠（GPU 诊断、GitHub 镜像前缀），新版本提示同步显示在导航圆点。
- [x] 修复 `M3 浅雾鼠尾草` 浅色主题环境背景过曝泛白（环境着色由加法溢出改为柔和混色晕染）；提高暗色主题（M1/M2）次要文字、选中态与语义徽章对比度；压缩窄窗设置行与分类条间距，保证 720×560 下卡片与悬浮底栏留出安全间距。
- [x] `iced` 使用 `image-without-codecs`，通过 `image` 仅启用 JPEG、PNG 和 WebP。本轮便携包从 49.68 MiB 降至 47.98 MiB。
- [x] 删除 `views.rs` 已停用的 `build_player_bar`，保留沉浸式播放器 HUD。
- [x] 四项 UI/UX 与动效专项优化：
  - **液态玻璃光学重构**：升级 `liquid_dock_refract.wgsl` 为 9 点双环平滑内柔焦（`r=4.2`）、清透 `tint`（`0.24–0.28`）、自适应 1px 暗/亮边缘轮廓与对角 `1.22px` 细高光；扩充 `MAX_REFRACT_SLOTS` 至 `12`（新增 `is_light`）；移除顶栏胶囊、底栏与播放器底栏外层 `container` 实线框及自折射阴影，底栏未选中图标静息全透明透出滑动水滴透镜；为滚动状态下的 `PEeK` 品牌补加磨砂衬底与顶栏渐变遮罩。
  - **连续弹性滚动引擎**：新增 `ScrollSpring`（240Hz 子步进临界阻尼 `ω=15.5` + 阻尼橡皮筋越界回弹 `ω=16.5/ζ=0.84`，`max 42/34px`）与 `SmoothScrollArea` / `OverscrollTranslate`（内嵌 `scrollable` 保持滚动条锚定），覆盖主页面纵向、首页与详情页全部横向滑轨及箭头平滑滚动，滚动中自动延迟卡片悬停防抖。
  - **中心锚点媒体卡片悬停动效**：新增 `PeekHoverCard`（基于原生 `renderer.with_transformation` 中心锚点缩放 `1.0→1.045×` / 按压 `0.965×`），同步柔影抬升、强调色描边渐显与快捷播放圆钮淡入，覆盖全部海报卡片及详情页分集/演职员卡片。
  - **悬停显现的滑轨边缘悬浮液态玻璃按钮**：移除标题栏全部左右箭头，统一在首页与详情页横向滑轨左右边缘 `8px` 垂直居中悬浮 `42×42`（章节条 `36×36`）真实折射液态玻璃圆钮，平时隐藏、悬停滑轨淡入、首尾自动隐去。
- [x] **播放器对齐原版 · 阶段一（视觉重做，以 `f:\embyplayer` 实际 Dart 代码为准）**：顶栏改为 `#070810` 渐变遮罩上的裸标题 + 等宽字幕 + 诊断图标 + `DIRECT PLAY │ 原画 ▾` 画质徽章 + 窗口钮（可拖拽移窗、双击最大化）；底部重做为晶体折射控制岛（圆角 28 / 最宽 960：章节轨 → 缓冲段 + 章节刻度 + 镜头拇指的 48px 时间轴 → 聚光金圆形主钮 + 图标化控制行 + 按键帽 Tooltip + 磁吸悬停）；HUD 改为 `3s` 自动隐藏与 `240/160ms` 滑入滑出；响应式断点与原版一致；黑边纯黑、时间 `m:ss`；常驻技术徽章与诊断卡从 HUD 移除（`sw-upload` 回退仍以琥珀徽章示警）；`--test-player` 注入假剧集/章节/音轨/缓冲并支持 `PEEK_TEST_PLAYER_PANEL` 直达任一状态；新增 `PeekLiquidSlider`、`widgets::backdrop`、`SlideY`、可选磁吸 `PeekHoverButton`；测试 60 → 78。
- [ ] 播放器对齐原版 · 阶段二（交互反馈）：单击切 HUD / 移动不唤醒 / 光标自动隐藏、快进反馈胶囊、长按与按住键倍速/倒退、悬停时间气泡已含于阶段一、`K/J/L/P/N` 快捷键、下集倒计时卡、跳过片头/片尾胶囊、「正在缓冲」胶囊。
- [ ] 播放器对齐原版 · 阶段三（核心面板）：倍速弹窗、音轨 / 字幕（延迟·样式·本地加载·拖拽）/ 选集 / 章节 / 画质（播放中切换）玻璃底部面板与右上诊断面板；设置页补「长按倍速」。
- [ ] 补齐 `Player` 迷你画中画 / 播放中浏览片库模式（如需）。
- [x] `git commit` 基线归档与远程同步（`https://github.com/lj2514321/peek_rs.git`）。
