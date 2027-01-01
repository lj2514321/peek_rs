//! System / Operate views: Login (with real Quick Connect), Local Library (with native picker
//! & 38px confirm delete dialog), and Settings (M3 Light Sage / M1 Mist / M2 Oatmeal presets).

use iced::font::{Family, Font, Weight};
use iced::widget::{
    button, column, container, pick_list, row, slider, stack, text, text_input, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};
use peek_domain::{
    AppThemePreset, HardwareDecodingMode, PlaybackBitrate, ServerKind, CARD_WIDTH_MAX,
    CARD_WIDTH_MIN,
};

use crate::icons::{icon, Icon};
use crate::messages::{Message, SettingsSection, Tab};
use crate::theme::{
    input_style, panel_style, pick_list_menu_style, pick_list_style, pill_button_style,
    primary_cta_style, slider_style, stage_panel_style, PeekPalette, FONT_BODY, FONT_DISPLAY,
    FONT_MONO, RADIUS_CAPSULE, RADIUS_CARD, RADIUS_INPUT,
};
use crate::updater::{UpdateStatus, APP_VERSION};
use crate::views::ViewState;
use crate::widgets::controls::{liquid_toggle, meta_pill, page_header};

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

const SETTINGS_SECTIONS: [SettingsSection; 5] = [
    SettingsSection::Appearance,
    SettingsSection::Playback,
    SettingsSection::Account,
    SettingsSection::Storage,
    SettingsSection::Updates,
];

const FONT_NAV: Font = Font {
    family: Family::Name("Segoe UI Variable Text"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};

const FONT_NAV_ACTIVE: Font = Font {
    family: Family::Name("Segoe UI Variable Text"),
    weight: Weight::Semibold,
    ..Font::DEFAULT
};

impl SettingsSection {
    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外观",
            Self::Playback => "播放",
            Self::Account => "账户与来源",
            Self::Storage => "存储与性能",
            Self::Updates => "更新与关于",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Appearance => "主题风格、媒体卡片尺寸与悬浮底栏外观",
            Self::Playback => "默认硬件解码与流媒体码率偏好",
            Self::Account => "当前连接的媒体服务器与登录状态",
            Self::Storage => "本地缓存管理与图形渲染后端信息",
            Self::Updates => "版本信息、自动更新与 GitHub 镜像设置",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Appearance => Icon::Palette,
            Self::Playback => Icon::Speed,
            Self::Account => Icon::Account,
            Self::Storage => Icon::Storage,
            Self::Updates => Icon::Refresh,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HwdecOption(HardwareDecodingMode);

impl std::fmt::Display for HwdecOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            HardwareDecodingMode::Automatic => "自动 (auto-copy)",
            HardwareDecodingMode::Software => "兼容软解 (no)",
        })
    }
}

const HWDEC_OPTIONS: [HwdecOption; 2] = [
    HwdecOption(HardwareDecodingMode::Automatic),
    HwdecOption(HardwareDecodingMode::Software),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BitrateOption(PlaybackBitrate);

impl std::fmt::Display for BitrateOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            PlaybackBitrate::Original => "原画",
            PlaybackBitrate::Mbps40 => "40 Mbps",
            PlaybackBitrate::Mbps20 => "20 Mbps",
            PlaybackBitrate::Mbps10 => "10 Mbps",
            PlaybackBitrate::Mbps120 => "120 Mbps",
            PlaybackBitrate::Mbps80 => "80 Mbps",
            PlaybackBitrate::Mbps5 => "5 Mbps",
        })
    }
}

const BITRATE_OPTIONS: [BitrateOption; 4] = [
    BitrateOption(PlaybackBitrate::Original),
    BitrateOption(PlaybackBitrate::Mbps40),
    BitrateOption(PlaybackBitrate::Mbps20),
    BitrateOption(PlaybackBitrate::Mbps10),
];

pub fn build_settings_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let narrow = s.window_size.width < 920.0;
    let active = s.settings_section;
    let has_update = s.update.has_badge();

    let header = page_header(
        "PREFERENCES",
        "设置",
        Some("管理外观主题、播放质量、账户与软件更新".into()),
        None,
        p,
    );
    let section_card = build_section_card(active, build_section_rows(s, active, p), p, narrow);

    let gap = if narrow { 10.0 } else { 16.0 };
    let mut col: iced::widget::Column<'a, Message> = column![header].spacing(gap);
    if narrow {
        col = col
            .push(build_settings_tabs(active, has_update, p))
            .push(section_card);
    } else {
        col = col.push(
            row![
                build_settings_sidebar(active, has_update, p),
                section_card,
            ]
            .spacing(20)
            .align_y(Alignment::Start)
            .width(Length::Fill),
        );
    }
    col.into()
}

fn settings_nav_style(
    p: PeekPalette,
    active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if active {
            let alpha = if p.is_light {
                if hovered { 0.28 } else { 0.18 }
            } else if hovered {
                0.18
            } else {
                0.11
            };
            Color { a: alpha, ..p.accent }
        } else if hovered {
            p.surface
        } else {
            Color::TRANSPARENT
        };
        let border_color = if active {
            Color { a: 0.55, ..p.accent }
        } else if hovered {
            p.outline
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                if p.is_light {
                    p.accent_light
                } else {
                    p.text_primary
                }
            } else if hovered {
                p.text_primary
            } else {
                p.text_secondary
            },
            border: Border {
                color: border_color,
                width: 1.0,
                radius: RADIUS_INPUT.into(),
            },
            ..Default::default()
        }
    }
}

fn update_badge_dot<'a>(p: PeekPalette) -> Element<'a, Message> {
    container(Space::new().width(Length::Fixed(8.0)).height(Length::Fixed(8.0)))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(p.favorite_rose)),
            border: Border {
                color: if p.is_light {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.92)
                } else {
                    Color::from_rgba(0.10, 0.12, 0.15, 0.92)
                },
                width: 1.5,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn build_settings_sidebar<'a>(
    active: SettingsSection,
    has_update: bool,
    p: PeekPalette,
) -> Element<'a, Message> {
    let mut col: iced::widget::Column<'a, Message> = column![].spacing(4);
    for section in SETTINGS_SECTIONS {
        let selected = section == active;
        let mut content: iced::widget::Row<'a, Message> = row![
            icon(
                section.icon(),
                16.0,
                if selected { p.accent_light } else { p.text_secondary },
            ),
            text(section.label())
                .size(13)
                .font(if selected { FONT_NAV_ACTIVE } else { FONT_NAV }),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        if section == SettingsSection::Updates && has_update {
            content = content
                .push(Space::new().width(Length::Fill))
                .push(update_badge_dot(p));
        }
        col = col.push(
            button(content)
                .on_press(Message::SettingsSelectSection(section))
                .width(Length::Fill)
                .padding([10, 12])
                .style(settings_nav_style(p, selected)),
        );
    }
    container(col)
        .width(Length::Fixed(204.0))
        .padding(10)
        .style(move |_| panel_style(p, RADIUS_CARD))
        .into()
}

fn build_settings_tabs<'a>(
    active: SettingsSection,
    has_update: bool,
    p: PeekPalette,
) -> Element<'a, Message> {
    let mut tabs: iced::widget::Row<'a, Message> = row![].spacing(4).width(Length::Fill);
    for section in SETTINGS_SECTIONS {
        let selected = section == active;
        let mut content: iced::widget::Row<'a, Message> = row![
            icon(
                section.icon(),
                14.0,
                if selected { p.accent_light } else { p.text_secondary },
            ),
            text(section.label())
                .size(12)
                .font(if selected { FONT_NAV_ACTIVE } else { FONT_NAV })
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if section == SettingsSection::Updates && has_update {
            content = content.push(update_badge_dot(p));
        }
        tabs = tabs.push(
            button(
                container(content)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
            .on_press(Message::SettingsSelectSection(section))
            .padding([5, 6])
            .width(Length::Fill)
            .style(settings_nav_style(p, selected)),
        );
    }
    container(tabs)
        .width(Length::Fill)
        .padding(3)
        .style(move |_| panel_style(p, RADIUS_CARD))
        .into()
}

fn build_section_card<'a>(
    section: SettingsSection,
    rows: Vec<Element<'a, Message>>,
    p: PeekPalette,
    narrow: bool,
) -> Element<'a, Message> {
    let mut col: iced::widget::Column<'a, Message> = column![
        text(section.label())
            .size(16)
            .font(FONT_DISPLAY)
            .color(p.text_primary),
        text(section.subtitle()).size(12).color(p.text_muted),
    ]
    .spacing(3);
    col = col.push(Space::new().height(Length::Fixed(if narrow { 0.0 } else { 4.0 })));
    for (i, row_el) in rows.into_iter().enumerate() {
        if i > 0 {
            col = col.push(thin_divider(p));
        }
        col = col.push(row_el);
    }
    container(col)
        .width(Length::Fill)
        .padding(if narrow {
            Padding {
                top: 12.0,
                right: 20.0,
                bottom: 6.0,
                left: 20.0,
            }
        } else {
            Padding {
                top: 20.0,
                right: 24.0,
                bottom: 12.0,
                left: 24.0,
            }
        })
        .style(move |_| panel_style(p, RADIUS_CARD))
        .into()
}

fn thin_divider<'a>(p: PeekPalette) -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color {
                a: p.tonal_border.a * 0.85,
                ..p.tonal_border
            })),
            ..Default::default()
        })
        .into()
}

fn row_desc<'a>(msg: String, color: Color) -> Element<'a, Message> {
    text(msg)
        .size(11.5)
        .color(color)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .into()
}

fn setting_row<'a>(
    title: &'a str,
    desc: Option<Element<'a, Message>>,
    control: Element<'a, Message>,
    p: PeekPalette,
) -> Element<'a, Message> {
    let mut left: iced::widget::Column<'a, Message> =
        column![text(title).size(13.5).color(p.text_primary)]
            .width(Length::Fill)
            .spacing(3);
    if let Some(desc) = desc {
        left = left.push(desc);
    }
    container(
        row![left, control]
            .spacing(20)
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding {
        top: 8.0,
        right: 0.0,
        bottom: 8.0,
        left: 0.0,
    })
    .into()
}

fn setting_row_text<'a>(
    title: &'a str,
    desc: &str,
    control: Element<'a, Message>,
    p: PeekPalette,
) -> Element<'a, Message> {
    setting_row(
        title,
        Some(row_desc(desc.to_string(), p.text_muted)),
        control,
        p,
    )
}

fn theme_swatch<'a>(preset: AppThemePreset) -> Element<'a, Message> {
    let pal = PeekPalette::for_preset(preset);
    let core = container(Space::new().width(Length::Fixed(7.0)).height(Length::Fixed(7.0)))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(pal.canvas)),
            border: Border {
                radius: 3.5.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    container(core)
        .width(Length::Fixed(14.0))
        .height(Length::Fixed(14.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(pal.accent)),
            border: Border {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.14),
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn theme_option_style(
    p: PeekPalette,
    active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if active {
            let alpha = if p.is_light {
                if hovered { 0.28 } else { 0.18 }
            } else if hovered {
                0.15
            } else {
                0.08
            };
            Color { a: alpha, ..p.accent }
        } else if hovered {
            p.surface
        } else {
            p.tonal_surface
        };
        let border_color = if active {
            Color {
                a: if p.is_light { 0.58 } else { 0.86 },
                ..p.accent
            }
        } else if hovered {
            p.outline
        } else {
            p.tonal_border
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                if p.is_light {
                    p.accent_light
                } else {
                    p.text_primary
                }
            } else if hovered {
                p.text_primary
            } else {
                p.text_secondary
            },
            border: Border {
                color: border_color,
                width: if active { 1.25 } else { 1.0 },
                radius: RADIUS_INPUT.into(),
            },
            ..Default::default()
        }
    }
}

fn theme_option<'a>(
    preset: AppThemePreset,
    label: &'a str,
    current: AppThemePreset,
    p: PeekPalette,
) -> Element<'a, Message> {
    let active = preset == current;
    button(
        container(
            row![
                theme_swatch(preset),
                text(label)
                    .size(12)
                    .font(if active { FONT_NAV_ACTIVE } else { FONT_NAV })
                    .wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill),
    )
    .on_press(Message::SetThemePreset(preset))
    .width(Length::Fixed(126.0))
    .padding([8, 10])
    .style(theme_option_style(p, active))
    .into()
}

fn dropdown_chevron<'a>(
    field: Element<'a, Message>,
    p: PeekPalette,
) -> Element<'a, Message> {
    let chevron = container(icon(Icon::ChevronDown, 13.0, p.text_secondary))
        .width(Length::Fixed(220.0))
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::Center)
        .padding(Padding {
            top: 0.0,
            right: 11.0,
            bottom: 0.0,
            left: 0.0,
        });
    stack![field, chevron].into()
}

fn build_section_rows<'a>(
    s: &ViewState<'a>,
    section: SettingsSection,
    p: PeekPalette,
) -> Vec<Element<'a, Message>> {
    match section {
        SettingsSection::Appearance => appearance_rows(s, p),
        SettingsSection::Playback => playback_rows(s, p),
        SettingsSection::Account => account_rows(s, p),
        SettingsSection::Storage => storage_rows(s, p),
        SettingsSection::Updates => update_rows(s, p),
    }
}

fn appearance_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    let theme_control: Element<'a, Message> = row![
        theme_option(
            AppThemePreset::MorandiLightSage,
            "M3 浅雾鼠尾草",
            s.settings.theme_preset,
            p,
        ),
        theme_option(
            AppThemePreset::ChampagneCinema,
            "M1 雾蓝灰",
            s.settings.theme_preset,
            p,
        ),
        theme_option(
            AppThemePreset::MonochromeCinema,
            "M2 燕麦陶土",
            s.settings.theme_preset,
            p,
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into();

    let cur_w = s
        .settings
        .card_width_px
        .clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
    let width_control: Element<'a, Message> = row![
        slider(
            CARD_WIDTH_MIN..=CARD_WIDTH_MAX,
            cur_w,
            Message::SetCardWidth,
        )
        .step(2.0_f32)
        .on_release(Message::CommitCardWidth)
        .width(Length::Fixed(140.0))
        .style(slider_style(p)),
        container(
            text(format!("{} px", cur_w.round() as u32))
                .size(12)
                .font(FONT_MONO)
                .color(p.text_primary),
        )
        .width(Length::Fixed(58.0))
        .align_x(Alignment::Center)
        .padding([4, 0])
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(p.tonal_surface)),
            border: Border {
                color: p.tonal_border,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }),
        button(text("重置").size(11.5))
            .on_press(Message::ResetCardWidth)
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([6, 12]),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into();

    vec![
        setting_row(
            "主题预设",
            Some(row_desc(
                "选择应用整体色调与明暗预设方案".to_string(),
                p.text_muted,
            )),
            theme_control,
            p,
        ),
        setting_row(
            "媒体卡片尺寸",
            Some(row_desc(
                format!(
                    "调整海报卡片基准宽度（{:.0}–{:.0} px）",
                    CARD_WIDTH_MIN, CARD_WIDTH_MAX
                ),
                p.text_muted,
            )),
            width_control,
            p,
        ),
        setting_row_text(
            "紧凑悬浮底栏",
            "缩小底部悬浮栏图标与间距，快捷键 Ctrl+B",
            liquid_toggle(s.compact_dock, Message::ToggleCompactDock, p),
            p,
        ),
    ]
}

fn playback_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    let hwdec_field: Element<'a, Message> = pick_list(
        &HWDEC_OPTIONS[..],
        Some(HwdecOption(s.settings.hardware_decoding_mode)),
        |choice: HwdecOption| Message::SetHwdec(choice.0),
    )
    .padding(Padding {
        top: 9.0,
        right: 32.0,
        bottom: 9.0,
        left: 12.0,
    })
    .text_size(12.5)
    .font(FONT_BODY)
    .width(Length::Fixed(220.0))
    .handle(pick_list::Handle::None)
    .style(pick_list_style(p))
    .menu_style(pick_list_menu_style(p))
    .into();
    let hwdec = dropdown_chevron(hwdec_field, p);

    let bitrate_field: Element<'a, Message> = pick_list(
        &BITRATE_OPTIONS[..],
        Some(BitrateOption(s.settings.max_streaming_bitrate)),
        |choice: BitrateOption| Message::SetBitrate(choice.0),
    )
    .padding(Padding {
        top: 9.0,
        right: 32.0,
        bottom: 9.0,
        left: 12.0,
    })
    .text_size(12.5)
    .font(FONT_BODY)
    .width(Length::Fixed(220.0))
    .handle(pick_list::Handle::None)
    .style(pick_list_style(p))
    .menu_style(pick_list_menu_style(p))
    .into();
    let bitrate = dropdown_chevron(bitrate_field, p);

    vec![
        setting_row_text(
            "硬件解码",
            "优先使用显卡硬解（auto-copy），兼容异常时切换兼容软解",
            hwdec,
            p,
        ),
        setting_row_text(
            "最大码率",
            "限制远程播放的流媒体码率上限，原画不触发转码",
            bitrate,
            p,
        ),
    ]
}

fn danger_pill_style(
    p: PeekPalette,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if hovered {
            if p.is_light {
                Color { a: 0.16, ..p.danger }
            } else {
                Color { a: 0.26, ..p.danger }
            }
        } else if p.is_light {
            p.tonal_surface
        } else {
            p.card_badge_bg
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.danger,
            border: Border {
                color: if hovered {
                    Color { a: 0.55, ..p.danger }
                } else {
                    p.tonal_border
                },
                width: 1.0,
                radius: RADIUS_CAPSULE.into(),
            },
            ..Default::default()
        }
    }
}

fn account_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    if let Some(sess) = s.session {
        let server_desc: Element<'a, Message> = column![
            text(format!("{} · {}", sess.user_name, sess.server.name))
                .size(11.5)
                .color(p.text_muted),
            text(sess.server.api_base_uri.to_string())
                .size(11)
                .font(FONT_MONO)
                .color(p.text_muted),
        ]
        .spacing(2)
        .into();
        vec![
            setting_row(
                "当前服务器",
                Some(server_desc),
                meta_pill("当前使用".into(), p, Some(p.success)),
                p,
            ),
            setting_row_text(
                "退出登录",
                "断开当前服务器会话；本地媒体库索引与缓存将保留",
                button(text("退出登录").size(12))
                    .on_press(Message::SignOut)
                    .style(danger_pill_style(p))
                    .padding([7, 14])
                    .into(),
                p,
            ),
        ]
    } else {
        vec![setting_row_text(
            "当前未登录",
            "连接 Jellyfin 或 Emby 服务器以同步媒体库与账户状态",
            button(text("前往登录").size(12))
                .on_press(Message::SwitchTab(Tab::Home))
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([7, 16])
                .into(),
            p,
        )]
    }
}

fn storage_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    let cache_row = setting_row(
        "媒体缓存",
        Some(row_desc(
            format!(
                "SQLite 缓存条目：{} 条，清理后不会影响账户与偏好设置",
                s.cache_count
            ),
            p.text_muted,
        )),
        button(text("清理媒体缓存").size(12))
            .on_press(Message::ClearCache)
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([7, 14])
            .into(),
        p,
    );
    let shortcuts_row = setting_row_text(
        "快捷键一览",
        "查看全局搜索、页面导航与播放器控制快捷键",
        button(text("查看快捷键").size(12))
            .on_press(Message::OpenShortcutsModal)
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([7, 14])
            .into(),
        p,
    );
    let advanced = advanced_disclosure(
        SettingsSection::Storage,
        s.settings_storage_advanced,
        gpu_detail_rows(s, p),
        p,
    );
    vec![cache_row, shortcuts_row, advanced]
}

fn gpu_detail_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    let adapter = if s.backend.adapter_name.trim().is_empty() {
        "未知图形适配器".to_string()
    } else {
        s.backend.adapter_name.clone()
    };
    let (fallback_desc, fallback_label, fallback_color) = if s.backend.fallback_used {
        (
            "主渲染后端不可用，已回退到兼容后端",
            "fallback=true",
            p.warning,
        )
    } else {
        (
            "原生图形路径运行正常，未触发回退",
            "fallback=false",
            p.success,
        )
    };
    vec![
        setting_row_text(
            "渲染后端",
            "当前选中的 wgpu 图形接口",
            meta_pill(s.backend.backend.to_string(), p, Some(p.projector_sky)),
            p,
        ),
        setting_row(
            "显卡适配器",
            Some(
                text(adapter)
                    .size(11.5)
                    .font(FONT_MONO)
                    .color(p.text_muted)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .into(),
            ),
            Space::new().width(0).height(0).into(),
            p,
        ),
        setting_row(
            "回退状态",
            Some(row_desc(fallback_desc.to_string(), p.text_muted)),
            meta_pill(fallback_label.to_string(), p, Some(fallback_color)),
            p,
        ),
    ]
}

fn update_status_line(s: &ViewState<'_>, p: PeekPalette) -> (String, Color) {
    match &s.update.status {
        UpdateStatus::Idle => (
            "启动应用时会自动检查 GitHub Releases 正式版更新".to_string(),
            p.text_muted,
        ),
        UpdateStatus::Checking => ("正在检查 GitHub Releases...".to_string(), p.projector_sky),
        UpdateStatus::UpToDate => (
            format!("当前版本 v{APP_VERSION} 已是最新版本"),
            p.success,
        ),
        UpdateStatus::Available(r) => (
            format!("发现新版本 {}（{}）", r.tag_name, r.install_kind.label()),
            p.accent_light,
        ),
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
            ..
        } => {
            let denom = (*total).max(release.asset_size).max(1);
            let pct = (*downloaded as f64 / denom as f64 * 100.0).round() as u32;
            (
                format!("正在下载 {}（{}%）", release.tag_name, pct),
                p.accent_light,
            )
        }
        UpdateStatus::Verifying(r) => (
            format!("正在校验 {} 的 SHA-256...", r.tag_name),
            p.projector_sky,
        ),
        UpdateStatus::Installing(r) => (
            format!("正在安装 {} 并重启...", r.tag_name),
            p.success,
        ),
        UpdateStatus::Error(e) => (e.clone(), p.danger),
    }
}

fn update_rows<'a>(s: &ViewState<'a>, p: PeekPalette) -> Vec<Element<'a, Message>> {
    let (status_text, status_color) = update_status_line(s, p);
    let check_busy = s.update.is_busy();
    let mut actions: iced::widget::Row<'a, Message> = row![
        button(
            text(if matches!(s.update.status, UpdateStatus::Checking) {
                "检查中..."
            } else {
                "检查更新"
            })
            .size(12),
        )
        .on_press_maybe((!check_busy).then_some(Message::UpdateCheckManual))
        .style(primary_cta_style(p, RADIUS_CAPSULE))
        .padding([7, 14]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if s.update.active_release().is_some() {
        actions = actions.push(
            button(text("查看更新").size(12))
                .on_press(Message::UpdateOpenModal)
                .style(pill_button_style(p, true, RADIUS_CAPSULE))
                .padding([7, 12]),
        );
    }
    actions = actions.push(
        button(text("打开发布页").size(12))
            .on_press(Message::UpdateOpenReleasePage(None))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([7, 12]),
    );

    let version_badges: Element<'a, Message> = row![
        meta_pill(format!("v{APP_VERSION}"), p, Some(p.accent_light)),
        meta_pill(s.update.install_kind.label().to_string(), p, None),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into();

    let mirror_input: Element<'a, Message> = text_input(
        "例如 https://mirror.example.com/",
        &s.settings.github_mirror_prefix,
    )
    .on_input(Message::UpdateMirrorChanged)
    .style(input_style(p))
    .size(12.5)
    .padding([8, 12])
    .width(Length::Fixed(240.0))
    .into();

    let advanced = advanced_disclosure(
        SettingsSection::Updates,
        s.settings_updates_advanced,
        vec![setting_row(
            "GitHub 镜像前缀",
            Some(row_desc(
                "可选加速前缀；留空时直连或自动跟随 Windows 系统代理".to_string(),
                p.text_muted,
            )),
            mirror_input,
            p,
        )],
        p,
    );

    vec![
        setting_row(
            "版本信息",
            Some(row_desc(
                format!("PEeK for Windows · 当前版本 v{APP_VERSION}"),
                p.text_muted,
            )),
            version_badges,
            p,
        ),
        setting_row_text(
            "自动检查更新",
            "启动时静默检查 GitHub Releases 正式版（自动跟随 Windows 系统代理）",
            liquid_toggle(
                s.settings.auto_check_updates,
                Message::UpdateToggleAutoCheck,
                p,
            ),
            p,
        ),
        setting_row(
            "检查更新",
            Some(row_desc(status_text, status_color)),
            actions.into(),
            p,
        ),
        advanced,
    ]
}

fn advanced_disclosure<'a>(
    section: SettingsSection,
    expanded: bool,
    advanced_rows: Vec<Element<'a, Message>>,
    p: PeekPalette,
) -> Element<'a, Message> {
    let header: Element<'a, Message> = button(
        container(
            row![
                icon(
                    if expanded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    14.0,
                    if expanded {
                        p.accent_light
                    } else {
                        p.text_muted
                    },
                ),
                text("高级选项")
                    .size(12.5)
                    .color(if expanded {
                        p.accent_light
                    } else {
                        p.text_secondary
                    }),
                Space::new().width(Length::Fill),
                text(if expanded { "收起" } else { "展开" })
                    .size(11.5)
                    .color(p.text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding([6, 8]),
    )
    .on_press(Message::SettingsToggleAdvanced(section))
    .width(Length::Fill)
    .style(move |_, status| {
        let hovered = matches!(
            status,
            button::Status::Hovered | button::Status::Pressed
        );
        button::Style {
            background: Some(Background::Color(if hovered {
                p.tonal_surface
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: RADIUS_INPUT.into(),
            },
            ..Default::default()
        }
    })
    .into();

    let mut col: iced::widget::Column<'a, Message> = column![header].spacing(0);
    if expanded {
        let mut inner: iced::widget::Column<'a, Message> = column![].spacing(0);
        for (i, row_el) in advanced_rows.into_iter().enumerate() {
            if i > 0 {
                inner = inner.push(thin_divider(p));
            }
            inner = inner.push(row_el);
        }
        col = col.push(
            container(inner)
                .width(Length::Fill)
                .padding([4, 14])
                .style(move |_| iced::widget::container::Style {
                    background: Some(Background::Color(if p.is_light {
                        p.tonal_surface
                    } else {
                        Color::from_rgba(0.0, 0.0, 0.0, 0.16)
                    })),
                    border: Border {
                        color: p.tonal_border,
                        width: 1.0,
                        radius: RADIUS_INPUT.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu_backend::BackendChoice;
    use crate::messages::Page;
    use crate::updater::{InstallKind, UpdateState};
    use crate::views::shell;
    use crate::views::tests::test_renderer;
    use iced::advanced::{layout::Limits, widget::Tree, Layout};
    use iced::Size;
    use peek_domain::{AuthenticatedServer, DiscoveredServer, PlaybackSettings, ServerKind};
    use std::collections::{HashMap, HashSet};

    fn assert_bounds_within(layout: Layout<'_>, max_w: f32, width: f32, section: SettingsSection) {
        let b = layout.bounds();
        assert!(
            b.x >= -0.5 && b.x + b.width <= max_w + 1.0,
            "settings overflow in {section:?} at window {width}: bounds={b:?}, max_w={max_w}"
        );
        for child in layout.children() {
            assert_bounds_within(child, max_w, width, section);
        }
    }

    #[test]
    fn settings_sections_cover_five_approved_categories() {
        let labels: Vec<&str> = SETTINGS_SECTIONS.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            ["外观", "播放", "账户与来源", "存储与性能", "更新与关于"]
        );
    }

    #[test]
    fn settings_page_lays_out_within_bounds_at_wide_and_narrow_widths() {
        let renderer = test_renderer();
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let motion = crate::motion::MotionState::new([0.5, 0.6, 0.5], [0.8, 0.7, 0.6]);
        let settings = PlaybackSettings::default();
        let backend = BackendChoice {
            backend: "vulkan".into(),
            adapter_name: "NVIDIA GeForce GTX 1660 SUPER".into(),
            fallback_used: false,
            reason: "test".into(),
        };
        let session = AuthenticatedServer {
            server: DiscoveredServer {
                kind: ServerKind::Jellyfin,
                name: "HomeMedia".into(),
                version: "10.10.7".into(),
                server_id: "srv-1".into(),
                api_base_uri: "http://media.example.test:8096/".parse().unwrap(),
            },
            user_id: "u-1".into(),
            user_name: "admin".into(),
            device_id: "dev-1".into(),
            access_token: "secret".into(),
        };
        let update = UpdateState::new(InstallKind::Portable);
        let empty_images = HashMap::new();
        let empty_set = HashSet::new();
        let empty_rails = HashMap::new();
        let local_draft = crate::local_library::LibraryDraft::default();
        let default_page = Page::Tab(Tab::Settings);
        let daily = crate::recommendations::DailyPicks::default();
        let frame = peek_mpv::FrameSnapshot::default();
        let saved_servers: Vec<peek_domain::ServerProfile> = Vec::new();

        for width in [720.0_f32, 919.0, 920.0, 1280.0, 1600.0] {
            let pad = shell::content_padding(width, 100.0);
            let max_w = (width - pad.left - pad.right).min(crate::theme::OPERATE_MAX_WIDTH);
            for section in SETTINGS_SECTIONS {
                for expanded in [false, true] {
                    let s = ViewState {
                        palette,
                        rounded_window: false,
                        window_size: Size::new(
                            width,
                            if width < 900.0 { 560.0 } else { 800.0 },
                        ),
                        compact_dock: false,
                        page: &default_page,
                        session: Some(&session),
                        saved_servers: &saved_servers,
                        settings: &settings,
                        settings_section: section,
                        settings_storage_advanced: expanded,
                        settings_updates_advanced: expanded,
                        backend: &backend,
                        cache_count: 41,
                        toast: None,
                        search_dropdown_open: false,
                        shortcuts_modal_open: false,
                        context_menu: None,
                        confirm_remove_local: None,
                        qc_modal_open: false,
                        qc_code: None,
                        qc_status: "",
                        qc_busy: false,
                        server_url_input: "",
                        discovered: None,
                        username_input: "",
                        password_input: "",
                        auth_error: None,
                        auth_busy: false,
                        home_loading: false,
                        daily: &daily,
                        resume_items: &[],
                        home_shelves: &[],
                        library_views: &[],
                        lib_parent_id: None,
                        lib_path: &[],
                        lib_sort: peek_domain::MediaLibrarySort::SortName,
                        lib_kind: peek_domain::MediaLibraryKindFilter::All,
                        lib_status: peek_domain::MediaLibraryStatusFilter::All,
                        lib_bulk_mode: false,
                        lib_selected: &empty_set,
                        lib_year: "",
                        lib_search: "",
                        lib_items: &[],
                        lib_total: 0,
                        lib_loading: false,
                        lib_sort_menu_open: false,
                        lib_filter_dialog_open: false,
                        lib_filter_draft_kind: peek_domain::MediaLibraryKindFilter::All,
                        lib_filter_draft_status: peek_domain::MediaLibraryStatusFilter::All,
                        lib_filter_draft_year: "",
                        lib_filter_draft_search: "",
                        lib_filter_year_error: None,
                        search_input: "",
                        search_history: &[],
                        search_results: &[],
                        search_loading: false,
                        favorites: &[],
                        favorites_loading: false,
                        has_undo_unfav: false,
                        actors: &[],
                        actors_total: 0,
                        actors_loading: false,
                        person_works: &[],
                        detail_item: None,
                        detail_seasons: &[],
                        detail_episodes: &[],
                        detail_similar: &[],
                        detail_selected_season: None,
                        detail_selected_source: None,
                        detail_overview_expanded: false,
                        detail_loading: false,
                        local_libraries: &[],
                        local_draft: &local_draft,
                        local_active_root: None,
                        local_current_dir: None,
                        local_entries: &[],
                        local_error: None,
                        local_strm_preview: None,
                        images: &empty_images,
                        active_title: None,
                        active_item_id: None,
                        player_paused: false,
                        player_pos_ms: 0,
                        player_dur_ms: 0,
                        player_seek_preview_ms: None,
                        player_hover_ms: None,
                        player_volume: 85.0,
                        player_muted: false,
                        player_speed: 1.0,
                        player_show_diag: false,
                        player_diag_text: "",
                        player_tracks: &[],
                        player_chapters: &[],
                        player_buffered_ms: 0,
                        player_method: None,
                        player_popover: crate::messages::PlayerPopover::None,
                        player_fullscreen: false,
                        player_hud_t: 1.0,
                        player_hud_slide: 0.0,
                        player_loading_stage: None,
                        player_error: None,
                        player_episodes: &[],
                        video_frame: &frame,
                        theme_preset: AppThemePreset::MorandiLightSage,
                        motion: &motion,
                        current_scroll_y: 0.0,
                        hero_index: 0,
                        poster_accent: None,
                        rail_offsets: &empty_rails,
                        rail_max_extents: &empty_rails,
                        shift_held: false,
                        update: &update,
                    };
                    let mut el = build_settings_page(&s);
                    let mut tree = Tree::new(el.as_widget());
                    let node = el.as_widget_mut().layout(
                        &mut tree,
                        &renderer,
                        &Limits::new(Size::ZERO, Size::new(max_w, f32::INFINITY)),
                    );
                    let layout = Layout::new(&node);
                    assert!(layout.bounds().height > 200.0);
                    assert_bounds_within(layout, max_w, width, section);
                }
            }
        }
    }
}
