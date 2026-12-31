//! Shared PEeK UI micro-components (`DESIGN.md` L1/L2 discipline):
//! - `keycap`: 5.5px Cascadia Mono keycap hint (`Ctrl+F`, `Ctrl+B`, `Esc`)
//! - `meta_pill`: quiet L1 tonal metadata chip
//! - `liquid_switch`: tactile pill toggle styled for M3 & dark Morandi palettes
//! - `glass_capsule` / `glass_capsule_alpha`: real `uBackdrop` refraction pills
//! - `window_rim`: theme-aware 1px native rounded-window specular rim

use iced::widget::shader::{self, Shader};
use iced::widget::{button, container, row, stack, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Rectangle};
use peek_gpu::RealDockRefractPrimitive;

use crate::icons::{icon, Icon};
use crate::messages::Message;
use crate::theme::{
    PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_WINDOW,
};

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

pub fn meta_pill<'a>(label: String, p: PeekPalette, color: Option<Color>) -> Element<'a, Message> {
    let fg = color.unwrap_or(p.text_secondary);
    container(text(label).size(11).color(fg))
        .padding([3, 9])
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(p.tonal_surface)),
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

/// Rest-to-lens inspired pill toggle switch (`PeekLiquidSwitch` visual parity).
pub fn liquid_switch<'a>(
    on: bool,
    label: &'a str,
    on_press: Message,
    p: PeekPalette,
) -> Element<'a, Message> {
    let track_bg = if on { p.accent } else { p.track_bg };
    let knob = container(Space::new().width(Length::Fixed(18.0)).height(Length::Fixed(18.0)))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color::WHITE)),
            border: Border {
                radius: 9.0.into(),
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.10),
                width: 0.5,
            },
            shadow: iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.22),
                offset: iced::Vector::new(0.0, 1.5),
                blur_radius: 4.0,
            },
            ..Default::default()
        });
    let track_inner = if on {
        row![Space::new().width(Length::Fill), knob]
    } else {
        row![knob, Space::new().width(Length::Fill)]
    }
    .align_y(Alignment::Center)
    .padding([3, 3]);

    let track = container(track_inner)
        .width(Length::Fixed(48.0))
        .height(Length::Fixed(24.0))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(track_bg)),
            border: Border {
                radius: 12.0.into(),
                color: if on {
                    Color::TRANSPARENT
                } else {
                    p.tonal_border
                },
                width: 1.0,
            },
            ..Default::default()
        });

    button(
        row![track, text(label).size(13).color(p.text_secondary)]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .on_press(on_press)
    .padding([4, 6])
    .style(|_, _| button::Style {
        background: None,
        ..Default::default()
    })
    .into()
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
