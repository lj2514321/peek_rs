//! Shared PEeK UI micro-components (`DESIGN.md` L1/L2 discipline):
//! - `keycap`: 5.5px Cascadia Mono keycap hint (`Ctrl+F`, `Ctrl+B`, `Esc`)
//! - `hud_keycap`: 10.5px keycap badge for player HUD tooltips
//! - `hud_tooltip`: 350ms keycap tooltip for player HUD controls (`PeekKeycapTooltip` parity)
//! - `meta_pill`: quiet L1 tonal metadata chip
//! - `liquid_toggle`: tactile pill toggle styled for M3 & dark Morandi palettes
//! - `glass_capsule` / `glass_capsule_alpha`: real `uBackdrop` refraction pills
//! - `window_rim`: theme-aware 1px native rounded-window specular rim

use std::time::Duration;

use iced::widget::shader::{self, Shader};
use iced::widget::{button, container, row, stack, text, tooltip, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Rectangle, Shadow, Vector};
use peek_gpu::RealDockRefractPrimitive;

use crate::icons::{icon, Icon};
use crate::messages::Message;
use crate::theme::{
    PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_WINDOW,
};
use crate::widgets::hover_button::hover_btn;

pub fn keycap<'a>(label: &'a str, p: PeekPalette) -> Element<'a, Message> {
    container(
        text(label)
            .size(10)
            .font(FONT_MONO)
            .color(p.text_muted),
    )
    .padding([2, 6])
    .style(move |_| iced::widget::container::Style {
        background: Some(Background::Color(p.tonal_surface)),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: 5.5.into(),
        },
        ..Default::default()
    })
    .into()
}

/// `PeekKeycapBadge` parity: 10.5px Cascadia Mono, `white@8%` fill, 0.9px `white@22%` rim, radius 5.5.
pub fn hud_keycap<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(10.5).font(FONT_MONO).color(Color::WHITE))
        .padding([2.5, 6.0])
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.08))),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.22),
                width: 0.9,
                radius: 5.5.into(),
            },
            ..Default::default()
        })
        .into()
}

/// `PeekKeycapTooltip` parity (`f:\embyplayer\lib\src\core\presentation\peek_keycap_badge.dart:57-139`):
/// 350ms delay, below the control, `#181A22@91%` smoked capsule (radius 8, 1px `white@22%`,
/// `black@45%` shadow) holding a 12px label and an optional keycap badge.
pub fn hud_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: String,
    key: Option<&'static str>,
) -> Element<'a, Message> {
    let mut popup = row![text(label).size(12).color(Color::WHITE)]
        .spacing(8)
        .align_y(Alignment::Center);
    if let Some(key) = key {
        popup = popup.push(hud_keycap(key));
    }
    tooltip(
        content,
        container(popup).padding([6.0, 10.0]),
        tooltip::Position::Bottom,
    )
    .gap(8)
    .padding(0)
    .delay(Duration::from_millis(350))
    .style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgba(
            0x18 as f32 / 255.0,
            0x1A as f32 / 255.0,
            0x22 as f32 / 255.0,
            0xE8 as f32 / 255.0,
        ))),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.22),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 10.0,
        },
        ..Default::default()
    })
    .into()
}

pub fn meta_pill<'a>(label: String, p: PeekPalette, color: Option<Color>) -> Element<'a, Message> {
    let fg = color.unwrap_or(p.text_secondary);
    let bg = if p.is_light {
        p.tonal_surface
    } else {
        p.card_badge_bg
    };
    container(text(label).size(11).color(fg))
        .padding([3, 9])
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: p.tonal_border,
                width: 1.0,
                radius: RADIUS_BADGE.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn page_header<'a>(
    eyebrow: &'a str,
    title: &'a str,
    subtitle: Option<String>,
    trailing: Option<Element<'a, Message>>,
    p: PeekPalette,
) -> Element<'a, Message> {
    let mut col = iced::widget::column![
        text(eyebrow)
            .size(11)
            .font(FONT_MONO)
            .color(p.accent_light),
        text(title).size(28).font(FONT_DISPLAY).color(p.text_primary),
    ]
    .spacing(4);
    if let Some(sub) = subtitle {
        col = col.push(text(sub).size(13).color(p.text_muted));
    }
    let mut r = row![col, Space::new().width(Length::Fill)].align_y(Alignment::Center);
    if let Some(tr) = trailing {
        r = r.push(tr);
    }
    r.into()
}

/// Label-less rest-to-lens pill toggle switch (`PeekLiquidSwitch` visual parity) for setting rows.
pub fn liquid_toggle<'a>(
    progress: f32,
    on_press: Message,
    p: PeekPalette,
) -> Element<'a, Message> {
    let t = progress.clamp(0.0, 1.0);
    let track_bg = Color { r: p.track_bg.r + (p.accent.r - p.track_bg.r) * t,
        g: p.track_bg.g + (p.accent.g - p.track_bg.g) * t,
        b: p.track_bg.b + (p.accent.b - p.track_bg.b) * t,
        a: p.track_bg.a + (p.accent.a - p.track_bg.a) * t };
    let knob = container(Space::new().width(Length::Fixed(18.0)).height(Length::Fixed(18.0)))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color { a: p.opacity, ..Color::WHITE })),
            border: Border {
                radius: 9.0.into(),
                color: if p.is_light {
                    Color::from_rgba(0.18, 0.20, 0.22, 0.30 * p.opacity)
                } else {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.18 * p.opacity)
                },
                width: if p.is_light { 0.9 } else { 0.7 },
            },
            shadow: iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.22 * p.opacity),
                offset: iced::Vector::new(0.0, 1.5),
                blur_radius: 4.0,
            },
            ..Default::default()
        });
    let track_inner = row![Space::new().width(Length::Fixed(24.0 * t)), knob]
        .align_y(Alignment::Center)
        .padding([3, 3]);

    let track = container(track_inner)
        .width(Length::Fixed(48.0))
        .height(Length::Fixed(24.0))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(track_bg)),
            border: Border {
                radius: 12.0.into(),
                color: Color { a: p.tonal_border.a * (1.0 - t), ..p.tonal_border },
                width: 1.0,
            },
            ..Default::default()
        });

    hover_btn(
        button(track)
            .on_press(on_press)
            .padding(0)
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            }),
    )
}

pub struct RealGlassPillProgram {
    pub slot: u8,
    pub radius: f32,
    pub bevel: f32,
    pub refract: f32,
    pub dispersion: f32,
    pub opacity: f32,
    pub is_light: bool,
    pub accent: [f32; 4],
    pub base_tint: [f32; 4],
}

impl shader::Program<Message> for RealGlassPillProgram {
    type State = ();
    type Primitive = RealDockRefractPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        RealDockRefractPrimitive {
            slot: self.slot,
            radius: self.radius,
            bevel: self.bevel,
            refract: self.refract,
            dispersion: self.dispersion,
            opacity: self.opacity,
            is_light: self.is_light,
            tint: self.base_tint,
            accent: self.accent,
            lens: [0.0, 0.0, 0.0, 0.0],
            glow: [0.0, 0.0, 1.0, 0.0],
            light: [0.0, 0.0, 1.0, 0.0],
        }
    }
}

#[allow(dead_code)]
pub fn glass_capsule<'a>(
    slot: u8,
    content: Element<'a, Message>,
    w: Length,
    h: f32,
    p: PeekPalette,
    tint_alpha: f32,
) -> Element<'a, Message> {
    glass_capsule_alpha(slot, content, w, h, p, tint_alpha, 1.0)
}

pub fn glass_capsule_alpha<'a>(
    slot: u8,
    content: Element<'a, Message>,
    w: Length,
    h: f32,
    p: PeekPalette,
    tint_alpha: f32,
    opacity: f32,
) -> Element<'a, Message> {
    let tint = p.glass_tint;
    let bg = Shader::new(RealGlassPillProgram {
        slot,
        radius: h * 0.5,
        bevel: 10.5,
        refract: 10.5,
        dispersion: 0.125,
        opacity: opacity.clamp(0.0, 1.0),
        is_light: p.is_light,
        accent: [p.accent.r, p.accent.g, p.accent.b, 0.34],
        base_tint: [tint.r, tint.g, tint.b, tint_alpha.clamp(0.12, 0.52)],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let fg = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    container(stack![bg, fg])
        .width(w)
        .height(Length::Fixed(h))
        .into()
}

pub fn window_rim(p: PeekPalette) -> Element<'static, Message> {
    let col = if p.is_light {
        Color::from_rgba(0.18, 0.20, 0.22, 0.16)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.16)
    };
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            border: Border {
                radius: RADIUS_WINDOW.into(),
                width: 1.0,
                color: col,
            },
            ..Default::default()
        })
        .into()
}

#[allow(dead_code)]
pub fn icon_button<'a>(
    kind: Icon,
    size: f32,
    on_press: Message,
    p: PeekPalette,
) -> Element<'a, Message> {
    button(
        container(icon(kind, size, p.text_secondary))
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(on_press)
    .padding(0)
    .style(move |_, status| iced::widget::button::Style {
        background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
            p.surface
        } else {
            Color::TRANSPARENT
        })),
        border: Border {
            radius: 16.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}
