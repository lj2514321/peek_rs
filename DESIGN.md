# Design System: PEeK (`peek-rs`)

Windows x64 原生 Rust 客户端（`iced 0.14.0` + `vendor/iced_wgpu` + `wgpu 27.0.1` + WGSL）的视觉材料、配色令牌、组件结构与动效物理规范。对应实现位于 [theme.rs](crates/peek-app/src/theme.rs)、[motion.rs](crates/peek-app/src/motion.rs) 与 [liquid_dock_refract.wgsl](assets/shaders/liquid_dock_refract.wgsl)。

---

## 1. 色彩体系（Morandi Palettes）

默认采用 **M3 · 莫兰迪浅雾鼠尾草**（亮色），同时保留两套暗场影院莫兰迪预设；沉浸式播放页 `Page::Player` 始终锁定暗场中性影院配色。

| 令牌 | M3 浅雾鼠尾草（默认亮色） | M1 香槟雾蓝灰（暗色） | M2 燕麦陶土（暗色） |
| :--- | :--- | :--- | :--- |
| `canvas` | `#E7E3DC` | `#232830` | `#2B2826` |
| `canvas_lift` | `#F3F0EA` | `#2F3540` | `#383431` |
| `search_surface` | `#EFECE6` | `#2B313B` | `#332F2D` |
| `accent` | `#6A7E71` | `#D8BFA0` | `#D9B49C` |
| `accent_light` | `#566A5D` | `#E7D3BA` | `#E8C9B5` |
| `on_accent` | `#F8F6F2` | `#241F19` | `#241C17` |
| `text_primary` | `#282D32` | `#F5F2EC` | `#F7F2EB` |
| `tonal_surface` | `rgba(255,255,255,0.58)` | `rgba(244,240,234,0.10)` | `rgba(247,241,233,0.105)` |
| `tonal_border` | `rgba(46,51,56,0.11)` | `rgba(244,240,234,0.17)` | `rgba(247,241,233,0.18)` |
| `glass_tint` | `rgba(251,250,247,0.27)` | `rgba(42,48,58,0.24)` | `rgba(52,47,44,0.25)` |
| `dock_tint` | `rgba(249,247,243,0.28)` | `rgba(38,44,54,0.26)` | `rgba(48,43,40,0.26)` |
| `scrim_top_alpha` | `0.64` | `0.68` | `0.68` |
| `scrim_bottom_alpha` | `0.26` | `0.28` | `0.28` |

---

## 2. 排版与布局规范

- **原生 Windows 11 字体栈**：
  - `FONT_DISPLAY`：`Segoe UI Variable Display`（Bold）— 标题、区块头、关键按钮。
  - `FONT_BODY`：`Segoe UI Variable Text` — 正文、简介、元信息。
  - `FONT_MONO`：`Cascadia Mono` — 分辨率、码率、计数、时间戳、快捷键帽 `keycap`。
- **内容最大宽度指引**：
  - `BROWSE_MAX_WIDTH`：`1440px`（首页、媒体库、搜索、收藏、演员、演员作品）
  - `DETAIL_MAX_WIDTH`：`1240px`（媒体详情页）
  - `OPERATE_MAX_WIDTH`：`960px`（本地媒体库、设置）
- **同心圆角层级**：`6`（Micro）/ `8`（Badge）/ `10`（Button）/ `12`（Input）/ `14`（Menu）/ `16`（Card）/ `24`（Stage）/ `28`（Capsule & 窗口外框）/ `38`（Alert 弹窗）。
- **单行截断**：所有海报卡片、剧集卡片与演职员卡片标题统一通过 CJK/ASCII 宽度感知函数 `truncate_for_width` 配合 `Wrapping::None`，避免跨行挤压错位。

---

## 3. 层级与光学材质（L1 / L2 / Scheme B）

- **L1 半透明内容面（`panel_style` / `stage_panel_style`）**：铺设在动态 `AmbientBackdrop` 之上，严禁使用不透明深炭黑大色块，也不在半透明容器内部挂载深色 `BoxShadow`。
- **L2 真实清透水晶液态玻璃（`RealDockRefractPrimitive`）**：
  - 由 `vendor/iced_wgpu/src/peek_backdrop.rs` 提供真实离屏 `scene_tex` / `snap_view` / `frozen_view`，驱动 `assets/shaders/liquid_dock_refract.wgsl`（**12 槽独立 uniform buffer**：`0` 底栏、`1..4` 顶栏胶囊、`5` 播放器 HUD 控制栏、`6..11` 悬浮滑轨左右按钮）。
  - **9 点双环平滑内柔焦**（中心 `0.20` + 4 对角 `±0.58r` 各 `0.12` + 4 正交 `±r` 各 `0.08`，`radius = 4.2`），轻度亮度稳定 `0.14`。
  - **清透核心着色曲线**：`core_tint_alpha = clamp(u.tint.a * (1.0 - 0.50 * curve), 0.0, 0.72)`，让外沿曲面保持锐利折射与色散。
  - **自适应边缘高光与轮廓**：`u.opt.w` 传递 `light_mode`，保留 `1.22px` 对角弯折细高光，低高光弧补加 `1.05px` 极细暗/亮自适应轮廓，彻底移除外层 `container` 实线边框与外阴影（防止 `snapshot_scene` 自折射黑影）。
- **Scheme B 烟熏渐变浮层（`smoked_panel_style`）**：用于上下文菜单、下拉菜单、Tooltip、对话框、快捷键弹窗与播放器诊断卡，保障高可读性。

---

## 4. 核心组件与动效物理

### 4.1 浮岛底栏（Magic UI `<Dock direction="middle">`）
- 外层固定 `stage_height`（`68px` / 紧凑 `58px`），内部垂直居中玻璃胶囊 `bar_height`（`58px` / 紧凑 `50px`）。
- 6 槽圆形图标徽章（`首页 / 媒体库 / 收藏 / 演员 | 本地 / 设置`）无钳制放大破框（`42→64px` / 紧凑 `36→54px`），余弦钟形衰减，自适应子步硬弹簧（`ω = 38.73, ζ = 1.55`）。
- 未选中图标底色静息全透明，直接透出 GPU 滑动凸面水滴透镜 `uLens`；选中项仅保留极轻强调色纱罩与底部 `12×3` 指示条（放大时平滑淡出）。支持 `>= 6px` 拖拽划动切页与 `40ms` 上方磨砂 Tooltip。

### 4.2 统一顶栏
- 左侧 `PEeK` 品牌采用独立磨砂胶囊衬底（`Padding { top: 4.0, right: 15.0, bottom: 4.0, left: 8.0 }`），防止滚动时与亮色 Hero 文字冲突。
- 返回、搜索/滚动标题、账户与快捷键、窗口控制均采用 `tint 0.30–0.34` 的真实折射胶囊，配 `30×30` 对比度增强圆形微徽章（`top_medallion_btn`）与 `40ms` 下方磨砂 Tooltip。

### 4.3 连续弹性滚动引擎（`SmoothScrollArea` + `OverscrollTranslate` + `ScrollSpring`）
- `240Hz` 子步进临界阻尼主滚动弹簧（`ω = 15.5`），滚轮连发保留速度、反向即时重锚；精细触控板微步保持 `1:1` 跟手。
- 边界阻尼橡皮筋越界回弹（`ω = 16.5, ζ = 0.84`，纵向最大 `42px` / 横向最大 `34px`），通过内嵌于 `scrollable` 内部的 `OverscrollTranslate` 执行位移，保持滚动条与裁剪边界稳固锚定。
- 支持 `Shift + 滚轮` 驱动悬停横向滑轨；滚动激活期间自动延迟卡片悬停，停稳后即时恢复。

### 4.4 媒体卡片悬停与精确飞入
- `PeekHoverCard` 基于 `iced_wgpu` 原生 `renderer.with_transformation` 实现零布局抖动的中心锚点弹簧缩放（海报/演员 `1.0 → 1.045×` / 按压 `0.965×`；16:9 分集 `1.0 → 1.035×` / 按压 `0.97×`）。
- 悬停平滑插值外投影、强调色描边与右下角 `36×36` 磨砂快捷播放圆钮淡入。
- `AnchorCard` 记录嵌套 `scrollable` 中的真实海报矩形与点击偏移，配合 `scroll_stack` 保存/恢复、`660ms` 展开 / `500ms` 收回与径向 `easeOutCubic` 液态穹顶波，实现 0–1px 精确飞出/飞回。

### 4.5 悬停显现的滑轨边缘悬浮液态玻璃按钮
- 标题栏不放任何翻页箭头；全部首页与详情页横向滑轨（`rail_resume` / `rail_shelf_*` / `rail_episodes` / `rail_chapters` / `rail_cast` / `rail_similar`）统一使用 `floating_rail_chrome`。
- `42×42`（章节条 `36×36`）圆形真实折射液态玻璃按钮（槽位 `6..11`）钉在左右边缘 `8px`、海报垂直中线处，平时隐藏、悬停滑轨平滑淡入、到达首尾自动隐去，单次步进可视宽度的 `0.78×`。

### 4.6 影院级媒体详情页
- 背景剧照由 `DetailBackdropPrimitive` 渲染（`PREMULTIPLIED_ALPHA_BLENDING`、`C¹` 平滑底部羽化至 `alpha = 0.0`、`0.35×` 视差），消除与 Bento 卡片的横向接缝。
- 结构：无框 Hero（严格锁定 `poster_rect`、`继续/从头播放`、`44×44` 圆形收藏/已看按钮）→ 可选 16:9 剧集选集轨（含分季切换）→ 3:2 剧情简介+可点击标签 / 媒体规格档案+多版本切换 Bento → 可选章节速跳条 → 1:1 演职员轨 → 相似推荐轨。

---

## 5. Do's and Don'ts

### Do
- 为同时渲染的每块 `RealDockRefractPrimitive` 分配独立槽位 `0..12` 并传入 `is_light`。
- 始终在 `scrollable` 内部挂载 `OverscrollTranslate` 以保留原生滚动条与裁剪区域锚定。
- 水平渐变使用 `Linear::new(Radians(FRAC_PI_2))`，垂直渐变使用 `Linear::new(Radians(PI))`。
- 缺封面海报使用 FNV-1a 确定性 6 组莫兰迪对角渐变占位卡 + 磨砂首字圆徽。

### Don't
- 不要在 `RealDockRefractPrimitive` 外层 `container` 上挂载 `BoxShadow` 或实线整圈 `Border`（会触发自折射黑影并遮盖对角高光）。
- 不要使用 CPU 假渐变/假光带替代真实离屏 `uBackdrop` 折射或 `RealDomeTransitionPrimitive`。
- 不要使用 `float` 将背景层叠放在 `scrollable` 之后（`iced 0.14` 中 `float` 绘制在普通兄弟之上）。
- 不要在滚动激活时触发卡片悬停放大，也不要让非加载态运行空转定时器。
