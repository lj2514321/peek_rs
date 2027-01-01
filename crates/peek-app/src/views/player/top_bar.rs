//! Player top bar (`_PlaybackTopBar` parity,
//! `f:\embyplayer\lib\src\features\player\presentation\playback_controls.dart:367-554`): a
//! `#070810` gradient scrim (`80% → 40% → 0` at stops `0 / 0.65 / 1`) carrying a bare 16/600 title
//! over a 9px tracked Cascadia Mono caption, with the right cluster of diagnostics, the
//! method / quality badge and (when windowed) the window controls. The bar doubles as the
//! drag-to-move surface; a double-click toggles maximize.

use iced::gradient::Linear;
use iced::widget::{button, container, mouse_area, row, stack, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Radians};

use crate::icons::{icon, Icon};
use crate::messages::{Message, PlayerPopover};
use crate::views::ViewState;

use super::buttons::{
    hud_icon_button, tracked, CAPTION, CHROME_SCRIM, SPOTLIGHT, TEXT_TERTIARY, WHITE,
};
use super::hud::fade;

/// Scrim fade-out height; the extra `22px` lets the gradient reach fully transparent.
const SCRIM_H: f32 = 112.0;
/// `_MethodBadge` hides the method word below this media width (`controls.dart:1200`).
const METHOD_LABEL_MIN_W: f32 = 560.0;
/// Below this width the caption line is dropped so long titles keep their room.
const CAPTION_MIN_W: f32 = 720.0;

pub fn build_top_bar<'a>(s: &ViewState<'a>, t: f32) -> Element<'a, Message> {
    let scrim = CHROME_SCRIM;
    let scrim_bg = container(Space::new().width(Length::Fill).height(Length::Fixed(SCRIM_H)))
        .style(move |_| container::Style {
            background: Some(Background::Gradient(
                Linear::new(Radians(std::f32::consts::PI))
                    .add_stop(0.0, fade(Color { a: 0.80, ..scrim }, t))
                    .add_stop(0.65, fade(Color { a: 0.40, ..scrim }, t))
                    .add_stop(1.0, Color::TRANSPARENT)
                    .into(),
            )),
            ..Default::default()
        });

    let drag_area = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::PlayerTopBarPressed)
        .on_release(Message::PlayerTopBarReleased);

    let back = hud_icon_button(
        Icon::ArrowBack,
        "退出播放",
        Some("Esc"),
        Message::PlayerStop,
        t,
        false,
    );

    let title = s.active_title.unwrap_or("播放器");
    let mut title_col = iced::widget::column![container(
        text(title)
            .size(16)
            .color(fade(WHITE, t))
            .wrapping(iced::widget::text::Wrapping::None)
    )
    .width(Length::Fill)
    .clip(true)]
    .width(Length::Fill);
    if s.window_size.width >= CAPTION_MIN_W {
        title_col = title_col
            .push(Space::new().height(3.0))
            .push(
                text(tracked("PEeK PRIVATE CINEMA"))
                    .size(9)
                    .font(crate::theme::FONT_MONO)
                    .color(fade(CAPTION, t)),
            );
    }

    let diagnostics = hud_icon_button(
        Icon::MonitorHeart,
        "播放诊断",
        Some("Ctrl+D"),
        Message::PlayerToggleDiagnostics,
        t,
        s.player_show_diag,
    );

    let mut right = row![diagnostics, method_badge(s, t)]
        .spacing(8.0)
        .align_y(Alignment::Center);
    // Guardrail: the explicit `sw-upload` fallback is never silent — it is the only transport
    // state that earns a permanent badge; the zero-copy path stays chrome-free.
    if s.video_frame.mode == peek_mpv::TransportMode::SoftwareUpload {
        right = right.push(fallback_badge(t));
    }
    if !s.player_fullscreen {
        right = right
            .push(Space::new().width(8.0))
            .push(hud_icon_button(
                Icon::Minimize,
                "最小化",
                None,
                Message::WindowMinimize,
                t,
                false,
            ))
            .push(Space::new().width(8.0))
            .push(hud_icon_button(
                Icon::Maximize,
                "最大化 / 还原",
                None,
                Message::WindowToggleMaximize,
                t,
                false,
            ))
            .push(Space::new().width(8.0))
            .push(close_button(t));
    }

    let content = row![
        back,
        Space::new().width(9.0),
        title_col,
        Space::new().width(12.0),
        right
    ]
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 12.0,
        right: 22.0,
        bottom: 38.0,
        left: 16.0,
    });

    container(stack![scrim_bg, drag_area, content])
        .width(Length::Fill)
        .into()
}

/// Amber pill shown only while the explicit `sw-upload` fallback transport is active.
fn fallback_badge(t: f32) -> Element<'static, Message> {
    let amber = Color::from_rgb8(0xD9, 0xB4, 0x82);
    container(
        row![
            icon(Icon::Alert, 13.0, fade(amber, t)),
            Space::new().width(6.0),
            text("软件上传（回退）").size(10).color(fade(amber, t)),
        ]
        .align_y(Alignment::Center),
    )
    .padding([6.0, 11.0])
    .style(move |_| container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.42 * t))),
        border: Border {
            color: Color { a: 0.45 * t, ..amber },
            width: 1.0,
            radius: 99.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Close keeps the rose hover wash the app's window chrome uses, on the same 36px hit-box.
fn close_button(t: f32) -> Element<'static, Message> {
    let rose = Color::from_rgb8(0xFB, 0x71, 0x85);
    let btn = crate::widgets::hover_button::PeekHoverButton::new(
        button(
            container(icon(Icon::Close, 20.0, fade(WHITE, t)))
                .width(Length::Fixed(super::buttons::ICON_BTN))
                .height(Length::Fixed(super::buttons::ICON_BTN))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .on_press(Message::WindowClose)
        .padding(0)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
                Color { a: 0.24 * t, ..rose }
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: 10.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    )
    .scales(1.04, 0.94)
    .magnetic(3.5);
    crate::widgets::controls::hud_tooltip(btn, "关闭".to_string(), None)
}

/// `_MethodBadge` (remote) or `_LocalSourceBadge` (local): `black@42%` pill with a 1px
/// `white@18%` rim; tapping the remote badge opens the quality sheet.
fn method_badge<'a>(s: &ViewState<'a>, t: f32) -> Element<'a, Message> {
    let Some(method) = s.player_method else {
        return Space::new().width(0).height(0).into();
    };
    let pill_bg = Color::from_rgba(0.0, 0.0, 0.0, 0.42 * t);
    let pill_border = Color::from_rgba(1.0, 1.0, 1.0, 0.18 * t);
    let pill_style = move |_: &iced::Theme| container::Style {
        background: Some(Background::Color(pill_bg)),
        border: Border {
            color: pill_border,
            width: 1.0,
            radius: 99.0.into(),
        },
        ..Default::default()
    };

    if method.is_local() {
        return container(
            row![
                icon(Icon::Storage, 14.0, fade(WHITE, t)),
                Space::new().width(6.0),
                text("本地直放").size(10).color(fade(WHITE, t)),
            ]
            .align_y(Alignment::Center),
        )
        .padding([6.0, 11.0])
        .style(pill_style)
        .into();
    }

    let bitrate = s.settings.max_streaming_bitrate;
    let mut content = row![].align_y(Alignment::Center);
    if s.window_size.width >= METHOD_LABEL_MIN_W {
        content = content
            .push(
                text(tracked(method.badge_label()))
                    .size(9)
                    .font(crate::theme::FONT_MONO)
                    .color(fade(TEXT_TERTIARY, t)),
            )
            .push(
                container(Space::new().width(1.0).height(11.0))
                    .padding([0.0, 8.0])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(Color::from_rgba(
                            1.0, 1.0, 1.0, 0.16 * t,
                        ))),
                        ..Default::default()
                    }),
            );
    }
    content = content
        .push(
            text(bitrate.compact_label())
                .size(9)
                .font(crate::theme::FONT_MONO)
                .color(fade(SPOTLIGHT, t)),
        )
        .push(Space::new().width(3.0))
        .push(icon(Icon::ChevronDown, 14.0, fade(TEXT_TERTIARY, t)));

    let btn = crate::widgets::hover_button::PeekHoverButton::new(
        button(content)
            .on_press(Message::PlayerTogglePopover(PlayerPopover::Quality))
            .padding(Padding {
                top: 6.0,
                right: 9.0,
                bottom: 6.0,
                left: 11.0,
            })
            .style(move |_, status| button::Style {
                background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.58 * t)
                } else {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.42 * t)
                })),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.18 * t),
                    width: 1.0,
                    radius: 99.0.into(),
                },
                ..Default::default()
            }),
    )
    .magnetic(3.0);
    crate::widgets::controls::hud_tooltip(
        btn,
        format!("画质上限：{}", bitrate.label()),
        None,
    )
}
