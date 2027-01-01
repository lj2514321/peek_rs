//! System / Operate views: Login (with real Quick Connect), Local Library (with native picker
//! & 38px confirm delete dialog), and Settings (M3 Light Sage / M1 Mist / M2 Oatmeal presets).

use iced::widget::{button, column, container, row, slider, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length};
use peek_domain::{
    AppThemePreset, HardwareDecodingMode, PlaybackBitrate, ServerKind, CARD_WIDTH_MAX,
    CARD_WIDTH_MIN,
};

use crate::icons::{icon, Icon};
use crate::messages::Message;
use crate::theme::{
    input_style, panel_style, pill_button_style, primary_cta_style, slider_style,
    stage_panel_style, PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_CAPSULE, RADIUS_CARD,
    RADIUS_INPUT,
};
use crate::views::ViewState;
use crate::widgets::controls::{liquid_switch, meta_pill, page_header};

pub fn build_login_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let ambient = s.motion.cur_glow_a;
    let mut card = column![
        text("PRIVATE SCREENING ROOM").size(11).font(FONT_MONO).color(p.accent_light),
        text("连接 Jellyfin / Emby 服务器").size(26).font(FONT_DISPLAY).color(p.text_primary),
        text("输入主机、端口或反向代理地址，自动探测 /System/Info/Public 与 /emby/ 路径。")
            .size(13)
            .color(p.text_secondary),
        row![
            text_input("https://nas.example.com:8096", s.server_url_input)
                .on_input(Message::ServerUrlChanged)
                .on_submit(Message::DiscoverServer)
                .style(input_style(p))
                .padding([12, 14])
                .width(Length::Fill),
            button(text(if s.auth_busy { "探测中..." } else { "探测服务器" }).size(13))
                .on_press(Message::DiscoverServer)
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([11, 20]),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(14);

    if let Some(srv) = s.discovered {
        let mut auth_actions = row![
            button(text(if s.auth_busy { "登录中..." } else { "密码登录" }).size(14))
                .on_press(Message::SignIn)
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([10, 26]),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        if srv.kind == ServerKind::Jellyfin {
            auth_actions = auth_actions.push(
                button(
                    row![icon(Icon::QrCode, 14.0, p.text_primary), text("Quick Connect").size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::QuickConnectStart)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([10, 18]),
            );
        }

        card = card.push(
            container(
                column![
                    text(format!("已识别 {} · {} (v{})", srv.kind.label(), srv.name, srv.version))
                        .size(13)
                        .color(p.success),
                    text(format!("API 根路径：{}", srv.api_base_uri))
                        .size(12)
                        .font(FONT_MONO)
                        .color(p.text_muted),
                    text_input("用户名", s.username_input)
                        .on_input(Message::UsernameChanged)
                        .style(input_style(p))
                        .padding([10, 12]),
                    text_input("密码", s.password_input)
                        .secure(true)
                        .on_input(Message::PasswordChanged)
                        .on_submit(Message::SignIn)
                        .style(input_style(p))
                        .padding([10, 12]),
                    auth_actions,
                ]
                .spacing(10),
            )
            .padding(16)
            .width(Length::Fill)
            .style(move |_| panel_style(p, RADIUS_CARD)),
        );
    }

    if let Some(err) = s.auth_error {
        card = card.push(text(err).size(13).color(p.danger));
    }

    if !s.saved_servers.is_empty() {
        let mut saved_col = column![text("已保存的服务器账户").size(13).color(p.text_secondary)].spacing(8);
        for prof in s.saved_servers {
            saved_col = saved_col.push(
                button(
                    row![
                        text(format!("{} · {}", prof.user_name, prof.name))
                            .size(13)
                            .color(p.text_primary),
                        Space::new().width(Length::Fill),
                        meta_pill(prof.kind.label().to_string(), p, Some(p.accent_light)),
                    ]
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([10, 14])
                .on_press(Message::SwitchSavedAccount(prof.clone()))
                .style(pill_button_style(p, false, RADIUS_INPUT)),
            );
        }
        card = card.push(saved_col);
    }

    container(
        container(card)
            .max_width(560.0)
            .padding(28)
            .style(move |_| stage_panel_style(p, ambient)),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .padding([40, 0])
    .into()
}

pub fn build_local_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let mut col = column![
        page_header(
            "LOCAL & STRM",
            "本地媒体库",
            Some("管理本地视频目录或 .strm 索引，直接由 libmpv 零拷贝播放。".into()),
            None,
            p,
        ),
        container(
            column![
                row![
                    text_input("名称（如：电影收藏）", s.local_draft.name())
                        .on_input(Message::LocalNewNameChanged)
                        .style(input_style(p))
                        .padding([10, 12])
                        .width(Length::Fixed(180.0)),
                    text_input("绝对路径（如：D:\\Videos）", &s.local_draft.path)
                        .on_input(Message::LocalNewPathChanged)
                        .style(input_style(p))
                        .padding([10, 12])
                        .width(Length::Fill),
                    button(
                        row![icon(Icon::Folder, 14.0, p.text_primary), text("浏览").size(12)]
                            .spacing(5)
                            .align_y(Alignment::Center),
                    )
                    .on_press(Message::LocalPickFolder)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([10, 14]),
                    button(
                        row![icon(Icon::Plus, 14.0, p.on_accent), text("添加").size(12)]
                            .spacing(5)
                            .align_y(Alignment::Center),
                    )
                    .on_press(Message::LocalAddLibrary)
                    .style(primary_cta_style(p, RADIUS_CAPSULE))
                    .padding([10, 18]),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(10),
        )
        .padding(18)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_CARD)),
    ]
    .spacing(16);

    if let Some(err) = s.local_error {
        col = col.push(text(err).size(13).color(p.danger));
    }

    if let Some(root) = s.local_active_root {
        let cur = s.local_current_dir.unwrap_or(&root.path);
        col = col.push(
            row![
                button(
                    row![icon(Icon::Back, 14.0, p.text_primary), text("上一级").size(12)]
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::LocalNavigateUp)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([7, 14]),
                text(cur).size(12).font(FONT_MONO).color(p.text_muted),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        let mut entries_col = column![].spacing(8);
        for e in s.local_entries {
            let is_dir = e.kind == peek_domain::MediaItemKind::Folder;
            let is_strm = e.container.as_deref() == Some("strm");
            let path = e.source_path.clone().unwrap_or_default();
            let msg = if is_dir {
                Message::LocalOpenFolder(path.clone())
            } else {
                Message::TriggerPlayPlaceholder(e.clone())
            };
            entries_col = entries_col.push(
                container(
                    row![
                        icon(
                            if is_dir { Icon::Folder } else { Icon::Play },
                            15.0,
                            if is_dir { p.projector_sky } else { p.accent },
                        ),
                        text(&e.name).size(13).color(p.text_primary),
                        Space::new().width(Length::Fill),
                        if is_strm {
                            button(text("预览目标").size(11))
                                .on_press(Message::LocalResolveStrm(path))
                                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                                .padding([5, 10])
                        } else {
                            button(text(if is_dir { "打开" } else { "播放" }).size(11))
                                .on_press(msg.clone())
                                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                                .padding([5, 10])
                        },
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding([10, 14])
                .width(Length::Fill)
                .style(move |_| panel_style(p, RADIUS_CARD)),
            );
        }
        col = col.push(entries_col);
        if let Some(prev) = s.local_strm_preview {
            col = col.push(
                container(text(format!("STRM 目标：{prev}")).size(12).font(FONT_MONO).color(p.projector_sky))
                    .padding(12)
                    .width(Length::Fill)
                    .style(move |_| panel_style(p, RADIUS_CARD)),
            );
        }
    } else if s.local_libraries.is_empty() {
        col = col.push(
            container(
                text("尚未添加本地媒体库，在上方填入或浏览目录路径即可添加。")
                    .size(13)
                    .color(p.text_muted),
            )
            .padding(28)
            .width(Length::Fill)
            .style(move |_| panel_style(p, RADIUS_CARD)),
        );
    } else {
        for lib in s.local_libraries {
            col = col.push(
                container(
                    row![
                        icon(Icon::Folder, 18.0, p.accent),
                        column![
                            text(&lib.name).size(14).color(p.text_primary),
                            text(&lib.path).size(11).font(FONT_MONO).color(p.text_muted),
                        ]
                        .spacing(2),
                        Space::new().width(Length::Fill),
                        button(text("浏览").size(12))
                            .on_press(Message::LocalOpenRoot(lib.clone()))
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([6, 14]),
                        button(icon(Icon::Trash, 14.0, p.danger))
                            .on_press(Message::OpenConfirmRemoveLocal {
                                id: lib.id.clone(),
                                name: lib.name.clone(),
                            })
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([6, 10]),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding([14, 18])
                .width(Length::Fill)
                .style(move |_| panel_style(p, RADIUS_CARD)),
            );
        }
    }

    col.into()
}

pub fn build_settings_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;

    let active_src: Element<'a, Message> = if let Some(sess) = s.session {
        container(
            row![
                container(Space::new().width(Length::Fixed(3.0)).height(Length::Fixed(38.0))).style(
                    move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.accent)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                ),
                column![
                    row![
                        text(format!("{} · {}", sess.user_name, sess.server.name))
                            .size(14)
                            .font(FONT_DISPLAY)
                            .color(p.text_primary),
                        meta_pill("当前使用".into(), p, Some(p.success)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(sess.server.api_base_uri.to_string())
                        .size(11)
                        .font(FONT_MONO)
                        .color(p.text_muted),
                ]
                .spacing(4),
                Space::new().width(Length::Fill),
                button(text("退出登录").size(12))
                    .on_press(Message::SignOut)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([7, 14]),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding([16, 20])
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_CARD))
        .into()
    } else {
        container(text("当前未登录服务器").size(13).color(p.text_muted))
            .padding(18)
            .width(Length::Fill)
            .style(move |_| panel_style(p, RADIUS_CARD))
            .into()
    };

    column![
        page_header(
            "PREFERENCES",
            "设置",
            Some("外观预设、播放质量与当前放映源管理".into()),
            None,
            p,
        ),
        container(
            column![
                text("外观主题").size(15).font(FONT_DISPLAY).color(p.text_primary),
                row![
                    button(text("M3 浅雾鼠尾草（亮色）").size(13))
                        .on_press(Message::SetThemePreset(AppThemePreset::MorandiLightSage))
                        .style(pill_button_style(
                            p,
                            s.settings.theme_preset == AppThemePreset::MorandiLightSage,
                            RADIUS_CAPSULE,
                        ))
                        .padding([9, 18]),
                    button(text("M1 雾蓝灰（暗场）").size(13))
                        .on_press(Message::SetThemePreset(AppThemePreset::ChampagneCinema))
                        .style(pill_button_style(
                            p,
                            s.settings.theme_preset == AppThemePreset::ChampagneCinema,
                            RADIUS_CAPSULE,
                        ))
                        .padding([9, 18]),
                    button(text("M2 燕麦陶土（暖暗）").size(13))
                        .on_press(Message::SetThemePreset(AppThemePreset::MonochromeCinema))
                        .style(pill_button_style(
                            p,
                            s.settings.theme_preset == AppThemePreset::MonochromeCinema,
                            RADIUS_CAPSULE,
                        ))
                        .padding([9, 18]),
                ]
                .spacing(10),
                liquid_switch(
                    s.compact_dock,
                    "紧凑悬浮底栏（缩小图标与间距，快捷键 Ctrl+B）",
                    Message::ToggleCompactDock,
                    p,
                ),
                row![
                    text("媒体卡片尺寸").size(13).color(p.text_secondary),
                    card_preset_btn("紧凑 132px", 132.0, s.settings.card_width_px, p),
                    card_preset_btn("标准 168px", 168.0, s.settings.card_width_px, p),
                    card_preset_btn("宽松 216px", 216.0, s.settings.card_width_px, p),
                    card_preset_btn("大图 252px", 252.0, s.settings.card_width_px, p),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    slider(
                        CARD_WIDTH_MIN..=CARD_WIDTH_MAX,
                        s.settings
                            .card_width_px
                            .clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX),
                        Message::SetCardWidth,
                    )
                    .step(2.0_f32)
                    .on_release(Message::CommitCardWidth)
                    .width(Length::Fixed(240.0))
                    .style(slider_style(p)),
                    meta_pill(
                        format!("{} px", s.settings.card_width_px.round() as u32),
                        p,
                        Some(p.accent_light),
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(20)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_CARD)),
        container(
            column![
                text("播放默认设置").size(15).font(FONT_DISPLAY).color(p.text_primary),
                row![
                    text("硬件解码").size(13).color(p.text_secondary),
                    button(text("自动 (auto-copy)").size(12))
                        .on_press(Message::SetHwdec(HardwareDecodingMode::Automatic))
                        .style(pill_button_style(
                            p,
                            s.settings.hardware_decoding_mode == HardwareDecodingMode::Automatic,
                            RADIUS_CAPSULE,
                        ))
                        .padding([7, 14]),
                    button(text("兼容软解 (no)").size(12))
                        .on_press(Message::SetHwdec(HardwareDecodingMode::Software))
                        .style(pill_button_style(
                            p,
                            s.settings.hardware_decoding_mode == HardwareDecodingMode::Software,
                            RADIUS_CAPSULE,
                        ))
                        .padding([7, 14]),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    text("最大码率").size(13).color(p.text_secondary),
                    bitrate_btn("原画", PlaybackBitrate::Original, s.settings.max_streaming_bitrate, p),
                    bitrate_btn("40 Mbps", PlaybackBitrate::Mbps40, s.settings.max_streaming_bitrate, p),
                    bitrate_btn("20 Mbps", PlaybackBitrate::Mbps20, s.settings.max_streaming_bitrate, p),
                    bitrate_btn("10 Mbps", PlaybackBitrate::Mbps10, s.settings.max_streaming_bitrate, p),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(20)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_CARD)),
        active_src,
        container(
            column![
                text("渲染引擎与存储").size(15).font(FONT_DISPLAY).color(p.text_primary),
                text(format!(
                    "GPU 后端：{}（{} · fallback={}）",
                    s.backend.backend, s.backend.adapter_name, s.backend.fallback_used
                ))
                .size(12)
                .font(FONT_MONO)
                .color(p.projector_sky),
                text(format!("SQLite 缓存条目：{}", s.cache_count))
                    .size(12)
                    .font(FONT_MONO)
                    .color(p.text_muted),
                row![
                    button(text("清理媒体缓存").size(12))
                        .on_press(Message::ClearCache)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([7, 14]),
                    button(text("快捷键一览").size(12))
                        .on_press(Message::OpenShortcutsModal)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([7, 14]),
                ]
                .spacing(10),
            ]
            .spacing(10),
        )
        .padding(20)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_CARD)),
        build_update_card(s, p),
    ]
    .spacing(16)
    .into()
}

fn build_update_card<'a>(s: &ViewState<'a>, p: PeekPalette) -> Element<'a, Message> {
    use crate::updater::{UpdateStatus, APP_VERSION};

    let (status_text, status_color) = match &s.update.status {
        UpdateStatus::Idle => (format!("当前版本 v{APP_VERSION}（启动静默检查正式版）"), p.text_muted),
        UpdateStatus::Checking => ("正在检查 GitHub Releases...".to_string(), p.projector_sky),
        UpdateStatus::UpToDate => (format!("当前版本 v{APP_VERSION} 已是最新版本"), p.success),
        UpdateStatus::Available(r) => (format!("发现新版本 {}（{}）", r.tag_name, r.install_kind.label()), p.accent_light),
        UpdateStatus::Downloading { release, downloaded, total, .. } => {
            let denom = (*total).max(release.asset_size).max(1);
            let pct = (*downloaded as f64 / denom as f64 * 100.0).round() as u32;
            (format!("正在下载 {}（{}%）", release.tag_name, pct), p.accent_light)
        }
        UpdateStatus::Verifying(r) => (format!("正在校验 {} 的 SHA-256...", r.tag_name), p.projector_sky),
        UpdateStatus::Installing(r) => (format!("正在安装 {} 并重启...", r.tag_name), p.success),
        UpdateStatus::Error(e) => (e.clone(), p.danger),
    };

    let check_busy = s.update.is_busy();
    let mut actions = row![
        button(text(if matches!(s.update.status, UpdateStatus::Checking) { "检查中..." } else { "检查更新" }).size(12))
            .on_press_maybe((!check_busy).then_some(Message::UpdateCheckManual))
            .style(primary_cta_style(p, RADIUS_CAPSULE))
            .padding([7, 16]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if s.update.active_release().is_some() {
        actions = actions.push(
            button(text("查看更新").size(12))
                .on_press(Message::UpdateOpenModal)
                .style(pill_button_style(p, true, RADIUS_CAPSULE))
                .padding([7, 14]),
        );
    }
    actions = actions.push(
        button(text("打开发布页").size(12))
            .on_press(Message::UpdateOpenReleasePage(None))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([7, 14]),
    );

    container(
        column![
            row![
                text("软件更新").size(15).font(FONT_DISPLAY).color(p.text_primary),
                meta_pill(format!("v{APP_VERSION}"), p, Some(p.accent_light)),
                meta_pill(s.update.install_kind.label().to_string(), p, None),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(status_text).size(12.5).color(status_color),
            liquid_switch(
                s.settings.auto_check_updates,
                "启动时自动检查正式版更新（自动跟随 Windows 系统代理）",
                Message::UpdateToggleAutoCheck,
                p,
            ),
            column![
                text("GitHub 下载加速前缀（可选，默认留空直连/走系统代理）")
                    .size(12)
                    .color(p.text_secondary),
                text_input("例如 https://mirror.example.com/", &s.settings.github_mirror_prefix)
                    .on_input(Message::UpdateMirrorChanged)
                    .style(input_style(p))
                    .padding([8, 12])
                    .width(Length::Fill),
            ]
            .spacing(6),
            actions,
        ]
        .spacing(12),
    )
    .padding(20)
    .width(Length::Fill)
    .style(move |_| panel_style(p, RADIUS_CARD))
    .into()
}

fn card_preset_btn<'a>(
    label: &'a str,
    width: f32,
    cur: f32,
    p: PeekPalette,
) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(Message::SetCardWidthPreset(width))
        .style(pill_button_style(p, (cur - width).abs() < 1.5, RADIUS_CAPSULE))
        .padding([6, 13])
        .into()
}

fn bitrate_btn<'a>(
    label: &'a str,
    b: PlaybackBitrate,
    cur: PlaybackBitrate,
    p: PeekPalette,
) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(Message::SetBitrate(b))
        .style(pill_button_style(p, b == cur, RADIUS_CAPSULE))
        .padding([7, 14])
        .into()
}

pub fn _unused_color(_c: Color) {}
