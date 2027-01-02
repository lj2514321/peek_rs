//! Floating overlays aligned with `f:\embyplayer\DESIGN.md`:
//! - `search_dropdown`: live `TopSearchBar` popover (`PeekSolidPanel`, `Ctrl+F`); the top-bar
//!   capsule is the single search input, this panel only lists results / recent searches
//! - `context_menu`: `14px` concentric pour-grow card menu (`6px` pad + `8px` row)
//! - `confirm_dialog`: `38px` Apple HIG confirm alert (`14px` inset + `24px` pill)
//! - `quick_connect_dialog`: live Jellyfin Quick Connect code + polling state
//! - `shortcuts_modal`: keyboard shortcut cheat sheet

use iced::widget::{button, column, container, mouse_area, row, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};
use peek_domain::{MediaItem, MediaLibraryKindFilter, MediaLibrarySort, MediaLibraryStatusFilter};

use crate::icons::{icon, Icon};
use crate::messages::{Message, SettingsMenu};
use crate::ui_motion::{SearchAnchor, SurfaceFrame};
use crate::widgets::motion_surface::MotionSurface;
use crate::theme::{
    input_style, pill_button_style, primary_cta_style, smoked_panel_style, PeekPalette,
    FONT_DISPLAY, FONT_MONO, RADIUS_ALERT, RADIUS_BADGE, RADIUS_CAPSULE, RADIUS_CARD, RADIUS_INPUT,
    RADIUS_MENU,
};
use crate::views::shell::TOP_STRIP_HEIGHT;
use crate::widgets::controls::keycap;

/// Results / recent-search list under the top-bar search input (no input of its own).
pub fn search_dropdown<'a>(
    query: &'a str,
    history: &'a [String],
    results: &'a [MediaItem],
    loading: bool,
    p: PeekPalette,
    frame: SurfaceFrame,
    anchor: SearchAnchor,
) -> Element<'a, Message> {
    let mut body = column![].spacing(8);

    if loading {
        body = body.push(text("正在检索...").size(12).color(p.text_muted));
    } else if !results.is_empty() && !query.trim().is_empty() {
        for item in results.iter().take(6) {
            let ic = if item.kind == peek_domain::MediaItemKind::Person {
                Icon::People
            } else {
                Icon::Play
            };
            let msg = if item.kind == peek_domain::MediaItemKind::Person {
                Message::OpenPersonWorks(item.clone())
            } else {
                Message::OpenDetail(item.clone(), None)
            };
            body = body.push(
                button(
                    row![
                        icon(ic, 14.0, p.accent),
                        text(&item.name).size(13).color(p.text_primary),
                        Space::new().width(Length::Fill),
                        text(item.kind.label()).size(11).color(p.text_muted),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .on_press(msg)
                .width(Length::Fill)
                .padding([8, 10])
                .style(menu_row_style(p, false)),
            );
        }
        body = body.push(
            button(text("查看全部搜索结果 →").size(12).color(p.accent_light))
                .on_press(Message::OpenSearch)
                .width(Length::Fill)
                .padding([7, 10])
                .style(menu_row_style(p, false)),
        );
    } else if !history.is_empty() {
        body = body.push(text("最近搜索").size(11).font(FONT_MONO).color(p.text_muted));
        for h in history.iter().take(5) {
            body = body.push(
                button(
                    row![
                        icon(Icon::History, 13.0, p.text_muted),
                        text(h).size(13).color(p.text_secondary),
                        Space::new().width(Length::Fill),
                        keycap("↵", p),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::SearchPickHistory(h.clone()))
                .width(Length::Fill)
                .padding([7, 10])
                .style(menu_row_style(p, false)),
            );
        }
    } else {
        body = body.push(text("输入片名或演员名后按 Enter 搜索。").size(12).color(p.text_muted));
    }

    let panel = container(body)
        .width(Length::Fixed(440.0))
        .padding(12)
        .style(move |_| smoked_panel_style(p, RADIUS_CARD));

    let panel = MotionSurface::new(iced::widget::opaque(panel))
        .interactive(frame.interactive && frame.progress == 1.0)
        .genie(frame.progress, anchor);

    // The outside-click catcher starts below the top strip, so the top-bar search input stays
    // interactive (caret, selection, focus) while the dropdown is open.
    MotionSurface::new(container(
        mouse_area(
            container(panel)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Start)
                .padding(Padding {
                    top: 2.0,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                }),
        )
        .on_press(Message::CloseOverlays),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Padding {
        top: TOP_STRIP_HEIGHT,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    ).interactive(frame.interactive).barrier_below(TOP_STRIP_HEIGHT)
    .into()
}

pub fn context_menu<'a>(
    item: &'a MediaItem,
    pos: [f32; 2],
    win_size: iced::Size,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let left = pos[0].min((win_size.width - 216.0).max(16.0)).max(16.0);
    let top = pos[1].min((win_size.height - 196.0).max(60.0)).max(60.0);

    let panel = container(
        column![
            ctx_row(Icon::Play, "立即播放", Message::TriggerPlayPlaceholder(item.clone()), p, false),
            ctx_row(
                if item.favorite { Icon::HeartFilled } else { Icon::Heart },
                if item.favorite { "取消收藏" } else { "加入收藏" },
                Message::ToggleFavorite(item.clone()),
                p,
                false,
            ),
            ctx_row(
                Icon::Info,
                "查看详情",
                Message::OpenDetail(item.clone(), None),
                p,
                false,
            ),
            ctx_row(
                Icon::Close,
                "关闭菜单",
                Message::CloseOverlays,
                p,
                false,
            ),
        ]
        .spacing(2),
    )
    .width(Length::Fixed(196.0))
    .padding(6) // 6px pad + 8px row radius = 14px concentric menu radius
    .style(move |_| smoked_panel_style(p, RADIUS_MENU));

    let panel = MotionSurface::new(iced::widget::opaque(panel))
        .translate(0.0, -6.0 * (1.0 - frame.progress))
        .scale(0.985 + 0.015 * frame.progress);

    MotionSurface::new(mouse_area(
        container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top,
                right: 0.0,
                bottom: 0.0,
                left,
            }),
    )
    .on_press(Message::CloseOverlays)
    ).interactive(frame.interactive).barrier()
    .into()
}

fn ctx_row<'a>(
    ic: Icon,
    label: &'a str,
    msg: Message,
    p: PeekPalette,
    danger: bool,
) -> Element<'a, Message> {
    let col = if danger { p.danger } else { p.text_primary };
    button(
        row![icon(ic, 14.0, if danger { p.danger } else { p.accent }), text(label).size(13).color(col)]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .on_press(msg)
    .width(Length::Fill)
    .padding([8, 10])
    .style(menu_row_style(p, danger))
    .into()
}

fn menu_row_style(
    p: PeekPalette,
    danger: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                if danger {
                    Color { a: 0.14 * p.opacity, ..p.danger }
                } else {
                    p.tonal_surface_elevated
                }
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: RADIUS_BADGE.into(),
                ..Default::default()
            },
            text_color: if danger { p.danger } else { p.text_primary },
            ..Default::default()
        }
    }
}

/// Apple HIG `38px` concentric confirmation alert (`14px` inset + `24px` 48px-pill buttons).
pub fn confirm_dialog<'a>(
    title: &'a str,
    body: &'a str,
    confirm_label: &'a str,
    on_confirm: Message,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let card = container(
        column![
            container(text(title).size(18).font(FONT_DISPLAY).color(p.text_primary))
                .width(Length::Fill)
                .align_x(Alignment::Center),
            container(text(body).size(13).color(p.text_secondary))
                .width(Length::Fill)
                .padding([0, 8])
                .align_x(Alignment::Center),
            Space::new().height(8),
            row![
                button(
                    container(text("取消").size(14))
                        .width(Length::Fill)
                        .height(Length::Fixed(48.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::CloseOverlays)
                .width(Length::Fill)
                .padding(0)
                .style(pill_button_style(p, false, 24.0)),
                button(
                    container(text(confirm_label).size(14))
                        .width(Length::Fill)
                        .height(Length::Fixed(48.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center),
                )
                .on_press(on_confirm)
                .width(Length::Fill)
                .padding(0)
                .style(primary_cta_style(p, 24.0)),
            ]
            .spacing(10),
        ]
        .spacing(12)
        .padding(Padding {
            top: 22.0,
            right: 14.0,
            bottom: 14.0,
            left: 14.0,
        }),
    )
    .width(Length::Fixed(360.0))
    .style(move |_| smoked_panel_style(p, RADIUS_ALERT));

    modal_scrim(card.into(), frame, Some(Message::CloseOverlays))
}

pub fn quick_connect_dialog<'a>(
    code: Option<&'a str>,
    status: &'a str,
    busy: bool,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let display_code = code.unwrap_or("------");
    let formatted = if display_code.len() == 6 {
        format!("{} {}", &display_code[..3], &display_code[3..])
    } else {
        display_code.to_string()
    };

    let card = container(
        column![
            row![
                icon(Icon::QrCode, 20.0, p.accent),
                text("Quick Connect 登录").size(18).font(FONT_DISPLAY).color(p.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text("在已登录的 Jellyfin 手机/网页端「快速连接」中输入以下验证码完成授权：")
                .size(13)
                .color(p.text_secondary),
            container(
                text(formatted)
                    .size(30)
                    .font(FONT_MONO)
                    .color(p.accent_light),
            )
            .width(Length::Fill)
            .padding([16, 20])
            .align_x(Alignment::Center)
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(p.tonal_surface)),
                border: Border {
                    color: p.tonal_border,
                    width: 1.0,
                    radius: RADIUS_INPUT.into(),
                },
                ..Default::default()
            }),
            text(status).size(12).color(p.projector_sky),
            Space::new().height(4),
            row![
                button(
                    container(text("取消").size(14))
                        .width(Length::Fill)
                        .height(Length::Fixed(46.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::QuickConnectCancel)
                .width(Length::Fill)
                .padding(0)
                .style(pill_button_style(p, false, 23.0)),
                button(
                    container(text(if busy { "申请中..." } else { "刷新验证码" }).size(14))
                        .width(Length::Fill)
                        .height(Length::Fixed(46.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::QuickConnectStart)
                .width(Length::Fill)
                .padding(0)
                .style(primary_cta_style(p, 23.0)),
            ]
            .spacing(10),
        ]
        .spacing(12)
        .padding(Padding {
            top: 22.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        }),
    )
    .width(Length::Fixed(400.0))
    .style(move |_| smoked_panel_style(p, RADIUS_ALERT));

    modal_scrim(card.into(), frame, Some(Message::CloseOverlays))
}

pub fn shortcuts_modal<'a>(p: PeekPalette, frame: SurfaceFrame) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let entries = [
        ("Ctrl + F", "打开实时全局搜索"),
        ("Ctrl + B", "切换悬浮底栏大小"),
        ("Ctrl + +/-/0", "放大 / 缩小 / 重置媒体卡片尺寸"),
        ("Ctrl + 1..6", "切换 首页 / 媒体库 / 收藏 / 演员 / 本地 / 设置"),
        ("Esc", "关闭浮层 / 退出全屏 / 停止播放并返回"),
        ("Space", "播放 / 暂停"),
        ("← / →", "快退 / 快进 10 秒（Shift + 方向键 30 秒）"),
        ("↑ / ↓ / 滚轮", "音量 ±5%"),
        ("M / F / F11", "静音 / 全屏切换"),
    ];
    let mut rows = column![
        row![
            icon(Icon::Keyboard, 18.0, p.accent),
            text("快捷键一览").size(18).font(FONT_DISPLAY).color(p.text_primary),
            Space::new().width(Length::Fill),
            button(text("关闭").size(12))
                .on_press(Message::CloseOverlays)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([6, 14]),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        Space::new().height(4),
    ]
    .spacing(8);

    for (k, desc) in entries {
        rows = rows.push(
            row![
                container(keycap(k, p)).width(Length::Fixed(128.0)),
                text(desc).size(13).color(p.text_secondary),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }

    let card = container(rows)
        .width(Length::Fixed(460.0))
        .padding(22)
        .style(move |_| smoked_panel_style(p, RADIUS_CARD + 6.0));

    modal_scrim(card.into(), frame, Some(Message::CloseOverlays))
}

pub fn library_sort_menu<'a>(
    current: MediaLibrarySort,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let options = [
        (MediaLibrarySort::SortName, "名称"),
        (MediaLibrarySort::DateCreatedDesc, "最新添加"),
        (MediaLibrarySort::PremiereDateDesc, "上映日期"),
        (MediaLibrarySort::CommunityRatingDesc, "评分"),
        (MediaLibrarySort::Random, "随机"),
    ];
    let mut col = column![].spacing(2);
    for (opt, label) in options {
        let selected = opt == current;
        col = col.push(
            button(
                row![
                    icon(
                        if selected { Icon::Check } else { Icon::Sort },
                        14.0,
                        if selected { p.accent_light } else { p.text_muted },
                    ),
                    text(label).size(13).color(if selected {
                        p.accent_light
                    } else {
                        p.text_primary
                    }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .on_press(Message::LibrarySetSort(opt))
            .width(Length::Fill)
            .padding([8, 10])
            .style(menu_row_style(p, false)),
        );
    }
    let panel = container(col)
        .width(Length::Fixed(188.0))
        .padding(6)
        .style(move |_| smoked_panel_style(p, RADIUS_MENU));

    let panel = MotionSurface::new(iced::widget::opaque(panel))
        .translate(0.0, -6.0 * (1.0 - frame.progress))
        .scale(0.985 + 0.015 * frame.progress);

    MotionSurface::new(mouse_area(
        container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: 230.0,
                right: 0.0,
                bottom: 0.0,
                left: 32.0,
            }),
    )
    .on_press(Message::CloseOverlays)
    ).interactive(frame.interactive).barrier()
    .into()
}

#[allow(clippy::too_many_arguments)]
pub fn library_filter_dialog<'a>(
    kind: MediaLibraryKindFilter,
    status: MediaLibraryStatusFilter,
    search: &'a str,
    year: &'a str,
    year_error: Option<&'a str>,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let kind_row = row![
        chip_btn("全部", kind == MediaLibraryKindFilter::All, Message::LibraryFilterDraftKind(MediaLibraryKindFilter::All), p),
        chip_btn("电影", kind == MediaLibraryKindFilter::Movie, Message::LibraryFilterDraftKind(MediaLibraryKindFilter::Movie), p),
        chip_btn("剧集", kind == MediaLibraryKindFilter::Series, Message::LibraryFilterDraftKind(MediaLibraryKindFilter::Series), p),
    ]
    .spacing(8);

    let status_row = row![
        chip_btn("全部", status == MediaLibraryStatusFilter::All, Message::LibraryFilterDraftStatus(MediaLibraryStatusFilter::All), p),
        chip_btn("未看", status == MediaLibraryStatusFilter::Unplayed, Message::LibraryFilterDraftStatus(MediaLibraryStatusFilter::Unplayed), p),
        chip_btn("已看", status == MediaLibraryStatusFilter::Played, Message::LibraryFilterDraftStatus(MediaLibraryStatusFilter::Played), p),
        chip_btn("续播", status == MediaLibraryStatusFilter::Resumable, Message::LibraryFilterDraftStatus(MediaLibraryStatusFilter::Resumable), p),
        chip_btn("收藏", status == MediaLibraryStatusFilter::Favorite, Message::LibraryFilterDraftStatus(MediaLibraryStatusFilter::Favorite), p),
    ]
    .spacing(8);

    let mut year_col = column![
        text("上映年份").size(13).font(FONT_DISPLAY).color(p.text_primary),
        text_input("留空表示所有年份", year)
            .on_input(Message::LibraryFilterDraftYear)
            .on_submit(Message::LibraryFilterApplyDraft)
            .style(input_style(p))
            .padding([10, 12])
            .width(Length::Fill),
    ]
    .spacing(8);
    if let Some(err) = year_error {
        year_col = year_col.push(text(err).size(12).color(p.danger));
    }

    let card = container(
        column![
            row![
                icon(Icon::Filter, 18.0, p.accent),
                text("筛选媒体库").size(18).font(FONT_DISPLAY).color(p.text_primary),
                Space::new().width(Length::Fill),
                button(icon(Icon::Close, 14.0, p.text_secondary))
                    .on_press(Message::CloseOverlays)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([6, 8]),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            column![
                text("关键词").size(13).font(FONT_DISPLAY).color(p.text_primary),
                text_input("输入片名或关键词...", search)
                    .on_input(Message::LibraryFilterDraftSearch)
                    .on_submit(Message::LibraryFilterApplyDraft)
                    .style(input_style(p))
                    .padding([10, 12])
                    .width(Length::Fill),
            ]
            .spacing(8),
            column![
                text("内容类型").size(13).font(FONT_DISPLAY).color(p.text_primary),
                kind_row,
            ]
            .spacing(8),
            column![
                text("观看状态").size(13).font(FONT_DISPLAY).color(p.text_primary),
                status_row,
            ]
            .spacing(8),
            year_col,
            Space::new().height(4),
            row![
                button(text("重置").size(13))
                    .on_press(Message::LibraryFilterResetDraft)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([9, 18]),
                Space::new().width(Length::Fill),
                button(text("取消").size(13))
                    .on_press(Message::CloseOverlays)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([9, 18]),
                button(text("应用筛选").size(13))
                    .on_press(Message::LibraryFilterApplyDraft)
                    .style(primary_cta_style(p, RADIUS_CAPSULE))
                    .padding([9, 22]),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(16)
        .padding(24),
    )
    .width(Length::Fixed(520.0))
    .style(move |_| smoked_panel_style(p, RADIUS_CARD + 8.0));

    modal_scrim(card.into(), frame, Some(Message::CloseOverlays))
}

fn chip_btn<'a>(label: &'a str, selected: bool, msg: Message, p: PeekPalette) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(msg)
        .style(pill_button_style(p, selected, RADIUS_CAPSULE))
        .padding([7, 14])
        .into()
}

fn modal_scrim<'a>(card: Element<'a, Message>, frame: SurfaceFrame, close: Option<Message>) -> Element<'a, Message> {
    let card = MotionSurface::new(iced::widget::opaque(card))
        .translate(0.0, 12.0 * (1.0 - frame.progress))
        .scale(0.98 + 0.02 * frame.progress);
    let scrim = container(card)
        .width(Length::Fill).height(Length::Fill)
        .align_x(Alignment::Center).align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color::from_rgba(0.08, 0.09, 0.11, 0.42 * frame.progress))),
            ..Default::default()
        });
    let surface: Element<'a, Message> = if let Some(close) = close {
        mouse_area(scrim).on_press(close).into()
    } else { scrim.into() };
    MotionSurface::new(surface).interactive(frame.interactive).barrier().into()
}

pub fn settings_menu<'a>(kind: SettingsMenu, anchor: iced::Rectangle, highlighted: usize,
    settings: &peek_domain::PlaybackSettings, window: iced::Size, p: PeekPalette,
    frame: SurfaceFrame) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    let selected = kind.selected(settings);
    let options = kind.options();
    let height = options.len() as f32 * 36.0 + 12.0;
    let width = anchor.width.max(180.0).min(window.width - 32.0);
    let top = if anchor.y + anchor.height + 6.0 + height <= window.height - 16.0 {
        anchor.y + anchor.height + 6.0
    } else { (anchor.y - height - 6.0).max(16.0) };
    let left = anchor.x.clamp(16.0, (window.width - width - 16.0).max(16.0));
    let mut rows = column![].spacing(2);
    for (i, (label, message)) in options.into_iter().enumerate() {
        rows = rows.push(button(row![
            icon(if i == selected { Icon::Check } else { Icon::ChevronRight }, 13.0,
                if i == selected { p.accent_light } else { Color::TRANSPARENT }),
            text(label).size(12.5).color(p.text_primary),
        ].spacing(9).align_y(Alignment::Center))
            .on_press(message).width(Length::Fill).padding([8, 10])
            .style(pill_button_style(p, i == highlighted, RADIUS_BADGE)));
    }
    let panel = container(rows).width(width).padding(6)
        .style(move |_| smoked_panel_style(p, RADIUS_MENU));
    let panel = MotionSurface::new(iced::widget::opaque(panel))
        .translate(0.0, -5.0 * (1.0 - frame.progress));
    let surface = mouse_area(container(panel).width(Length::Fill).height(Length::Fill)
        .padding(Padding { top, left, right: 0.0, bottom: 0.0 }))
        .on_press(Message::CloseOverlays);
    MotionSurface::new(surface).interactive(frame.interactive).barrier().menu_keys().into()
}

pub fn update_dialog<'a>(
    u: &'a crate::updater::UpdateState,
    _settings: &'a peek_domain::PlaybackSettings,
    p: PeekPalette,
    frame: SurfaceFrame,
) -> Element<'a, Message> {
    let p = p.faded(frame.progress);
    use crate::updater::{format_bytes_mb, UpdateStatus, APP_VERSION, RELEASES_PAGE_URL};

    let mut body = column![].spacing(14);
    let can_close = !matches!(u.status, UpdateStatus::Installing(_));

    let header = row![
        icon(Icon::Refresh, 18.0, p.accent),
        text("软件更新").size(18).font(FONT_DISPLAY).color(p.text_primary),
        Space::new().width(Length::Fill),
        container(text(u.install_kind.label()).size(11).color(p.accent_light))
            .padding([3, 9])
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(p.accent_soft)),
                border: Border {
                    color: Color { a: 0.35 * p.opacity, ..p.accent },
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
        button(icon(Icon::Close, 14.0, p.text_secondary))
            .on_press_maybe(can_close.then_some(Message::UpdateCloseModal))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([6, 8]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    body = body.push(header);

    match &u.status {
        UpdateStatus::Available(rel) => {
            let notes = if rel.body.trim().is_empty() {
                "此版本暂无附加更新说明，点击下方按钮即可自动下载并校验升级。".to_string()
            } else {
                rel.body.trim().to_string()
            };
            body = body
                .push(
                    row![
                        text(format!("v{APP_VERSION}  →  {}", rel.tag_name))
                            .size(15)
                            .font(FONT_MONO)
                            .color(p.accent_light),
                        Space::new().width(Length::Fill),
                        text(format!("约 {}", format_bytes_mb(rel.asset_size)))
                            .size(12)
                            .font(FONT_MONO)
                            .color(p.text_muted),
                    ]
                    .align_y(Alignment::Center),
                )
                .push(
                    container(
                        iced::widget::scrollable(
                            text(notes).size(12.5).color(p.text_secondary),
                        )
                        .height(Length::Shrink),
                    )
                    .max_height(220.0)
                    .width(Length::Fill)
                    .padding(12)
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.tonal_surface)),
                        border: Border {
                            color: p.tonal_border,
                            width: 1.0,
                            radius: 12.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .push(
                    row![
                        button(text("跳过此版本").size(12))
                            .on_press(Message::UpdateSkipVersion(rel.tag_name.clone()))
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 14]),
                        button(text("打开发布页").size(12))
                            .on_press(Message::UpdateOpenReleasePage(Some(rel.html_url.clone())))
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 14]),
                        Space::new().width(Length::Fill),
                        button(text("稍后").size(12))
                            .on_press(Message::UpdateCloseModal)
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 16]),
                        button(text("立即更新").size(13))
                            .on_press(Message::UpdateStartDownload)
                            .style(primary_cta_style(p, RADIUS_CAPSULE))
                            .padding([9, 22]),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
        }
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
            speed_bps,
        } => {
            let denom = (*total).max(release.asset_size).max(1);
            let frac = (*downloaded as f32 / denom as f32).clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            let bar_w = 468.0_f32;
            let fill_w = (bar_w * frac).max(if *downloaded > 0 { 6.0 } else { 0.0 });
            body = body
                .push(
                    text(format!("正在下载 {}（{}%）", release.tag_name, pct))
                        .size(14)
                        .font(FONT_DISPLAY)
                        .color(p.text_primary),
                )
                .push(
                    container(
                        container(Space::new().width(Length::Fixed(fill_w)).height(Length::Fixed(8.0)))
                            .style(move |_| iced::widget::container::Style {
                                background: Some(Background::Color(p.accent)),
                                border: Border {
                                    radius: 4.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                    )
                    .width(Length::Fixed(bar_w))
                    .height(Length::Fixed(8.0))
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.track_bg)),
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                )
                .push(
                    row![
                        text(format!(
                            "{} / {}",
                            format_bytes_mb(*downloaded),
                            format_bytes_mb(denom)
                        ))
                        .size(12)
                        .font(FONT_MONO)
                        .color(p.text_muted),
                        Space::new().width(Length::Fill),
                        text(format!("{}/s", format_bytes_mb(*speed_bps)))
                            .size(12)
                            .font(FONT_MONO)
                            .color(p.accent_light),
                    ]
                    .align_y(Alignment::Center),
                )
                .push(
                    row![
                        Space::new().width(Length::Fill),
                        button(text("取消下载").size(12))
                            .on_press(Message::UpdateCancelDownload)
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 18]),
                    ],
                );
        }
        UpdateStatus::Verifying(rel) => {
            body = body.push(
                text(format!("正在校验 {} 的 SHA-256 完整性...", rel.tag_name))
                    .size(13.5)
                    .color(p.text_secondary),
            ).push(row![
                Space::new().width(Length::Fill),
                button(text("取消更新").size(12))
                    .on_press(Message::UpdateCancelDownload)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([8, 18]),
            ]);
        }
        UpdateStatus::Installing(rel) => {
            body = body.push(
                text(format!("校验通过，正在准备安装 {} 并自动重启...", rel.tag_name))
                    .size(13.5)
                    .color(p.success),
            );
        }
        UpdateStatus::Error(err) => {
            body = body
                .push(text(err.as_str()).size(13).color(p.danger))
                .push(
                    row![
                        button(text("在浏览器打开").size(12))
                            .on_press(Message::UpdateOpenReleasePage(Some(
                                RELEASES_PAGE_URL.to_string(),
                            )))
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 14]),
                        Space::new().width(Length::Fill),
                        button(text("关闭").size(12))
                            .on_press(Message::UpdateCloseModal)
                            .style(pill_button_style(p, false, RADIUS_CAPSULE))
                            .padding([8, 16]),
                        button(text("重试检查").size(12))
                            .on_press(Message::UpdateCheckManual)
                            .style(primary_cta_style(p, RADIUS_CAPSULE))
                            .padding([8, 18]),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
        }
        UpdateStatus::Checking => {
            body = body.push(
                text("正在连接 GitHub Releases 检查更新...")
                    .size(13.5)
                    .color(p.text_secondary),
            );
        }
        UpdateStatus::UpToDate | UpdateStatus::Idle => {
            body = body
                .push(
                    text(format!("当前版本 v{APP_VERSION} 已是最新版本。"))
                        .size(13.5)
                        .color(p.success),
                )
                .push(row![
                    Space::new().width(Length::Fill),
                    button(text("关闭").size(12))
                        .on_press(Message::UpdateCloseModal)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([8, 18]),
                ]);
        }
    }

    let card = iced::widget::opaque(
        container(body.padding(24))
            .width(Length::Fixed(516.0))
            .style(move |_| smoked_panel_style(p, RADIUS_CARD + 8.0)),
    );

    modal_scrim(card.into(), frame, can_close.then_some(Message::UpdateCloseModal))
}
