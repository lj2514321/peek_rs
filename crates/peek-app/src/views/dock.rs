//! Centered Magic UI `<Dock direction="middle">` icon dock with circular medallions,
//! frosted hover tooltips, and a vertically centered real-refraction glass bar.
use std::time::Duration;

use iced::widget::shader::{self, Shader};
use iced::widget::{button, container, opaque, row, stack, text, tooltip, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Rectangle, Size, Vector};
use peek_gpu::RealDockRefractPrimitive;

use crate::dock::{DockLayout, DIVIDER_BEFORE, DIVIDER_WIDTH, GAP, ITEMS};
use crate::icons::icon;
use crate::messages::Message;
use crate::motion::MotionState;
use crate::theme::{smoked_panel_style, PeekPalette, FONT_DISPLAY};

pub(super) fn build(
    motion: &MotionState,
    palette: PeekPalette,
    window: Size,
    compact: bool,
    has_update: bool,
) -> Element<'static, Message> {
    let layout = motion.dock_layout(window, compact);
    let bar_h = layout.bar_height;
    let stage_h = layout.stage_height;
    let stage_pad = (stage_h - bar_h) * 0.5;
    let active = motion.dock_scrub_slot.unwrap_or(motion.dock_active_slot);
    let mut items = row![].spacing(GAP).align_y(Alignment::Center);

    for (i, (tab, glyph, label)) in ITEMS.into_iter().enumerate() {
        if i == DIVIDER_BEFORE {
            let line = container(Space::new().width(1.0).height(bar_h * 0.44)).style(move |_| {
                container::Style {
                    background: Some(Background::Color(Color {
                        a: palette.outline.a * 0.72,
                        ..palette.outline
                    })),
                    ..Default::default()
                }
            });
            items = items.push(container(line).center_x(DIVIDER_WIDTH).center_y(stage_h));
        }

        let selected = active == i;
        let diameter = layout.widths[i];
        let zoom = ((diameter - layout.base) / (layout.peak - layout.base)).clamp(0.0, 1.0);
        let icon_size = diameter * 0.46;
        let ink = if selected {
            palette.accent_light
        } else if zoom > 0.35 {
            palette.text_primary
        } else {
            palette.text_secondary
        };

        let disc_bg = if selected {
            Color {
                a: 0.10 + 0.08 * zoom,
                ..palette.accent
            }
        } else if zoom <= 0.02 {
            Color::TRANSPARENT
        } else if palette.is_light {
            Color::from_rgba(1.0, 1.0, 1.0, 0.34 * zoom)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.12 * zoom)
        };
        let disc_border = if selected {
            Color {
                a: 0.26 + 0.18 * zoom,
                ..palette.accent
            }
        } else if zoom <= 0.02 {
            Color::TRANSPARENT
        } else if palette.is_light {
            Color::from_rgba(0.18, 0.20, 0.22, 0.14 * zoom)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.16 * zoom)
        };
        let disc_shadow = if zoom > 0.04 {
            iced::Shadow {
                color: Color::from_rgba(
                    0.0,
                    0.0,
                    0.0,
                    if palette.is_light {
                        0.14 * zoom
                    } else {
                        0.22 * zoom
                    },
                ),
                offset: Vector::new(0.0, 3.0 + 4.0 * zoom),
                blur_radius: 8.0 + 10.0 * zoom,
            }
        } else {
            iced::Shadow::default()
        };

        let disc = container(icon(glyph, icon_size, ink))
            .center_x(diameter)
            .center_y(diameter)
            .style(move |_| container::Style {
                background: Some(Background::Color(disc_bg)),
                border: Border {
                    color: disc_border,
                    width: 1.0,
                    radius: (diameter * 0.5).into(),
                },
                shadow: disc_shadow,
                ..Default::default()
            });

        let mut face = stack![container(disc).center_x(diameter).center_y(stage_h)];
        if tab == crate::messages::Tab::Settings && has_update {
            let badge = container(Space::new().width(8.0).height(8.0)).style(move |_| {
                container::Style {
                    background: Some(Background::Color(palette.favorite_rose)),
                    border: Border {
                        color: if palette.is_light {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.92)
                        } else {
                            Color::from_rgba(0.10, 0.12, 0.15, 0.92)
                        },
                        width: 1.5,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            });
            face = face.push(
                container(badge)
                    .width(Length::Fixed(diameter))
                    .height(Length::Fixed(stage_h))
                    .align_x(Alignment::End)
                    .align_y(Alignment::Start)
                    .padding(Padding {
                        top: ((stage_h - diameter) * 0.5 + 3.0).max(2.0),
                        right: 4.0,
                        bottom: 0.0,
                        left: 0.0,
                    }),
            );
        }
        let dot_alpha = (1.0 - zoom * 1.4).clamp(0.0, 1.0);
        if selected && dot_alpha > 0.02 {
            let dot = container(Space::new().width(12.0).height(3.0)).style(move |_| {
                container::Style {
                    background: Some(Background::Color(Color {
                        a: dot_alpha,
                        ..ink
                    })),
                    border: Border {
                        radius: 1.5.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });
            face = face.push(
                container(dot)
                    .center_x(diameter)
                    .align_bottom(stage_h)
                    .padding(Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: stage_pad + 3.0,
                        left: 0.0,
                    }),
            );
        }

        let target = button(face)
            .on_press(Message::SwitchTab(tab))
            .padding(0)
            .style(button::text);
        let hint = container(
            text(label)
                .size(12)
                .font(FONT_DISPLAY)
                .color(palette.text_primary),
        )
        .padding([5, 10]);
        items = items.push(
            tooltip(target, hint, tooltip::Position::Top)
                .gap(10)
                .padding(0)
                .delay(Duration::from_millis(40))
                .style(move |_| smoked_panel_style(palette, 10.0)),
        );
    }

    let glass = Shader::new(DockGlass::new(&layout, motion, palette))
        .width(Length::Fill)
        .height(Length::Fill);
    let glass_capsule = container(glass)
        .width(layout.bounds.width)
        .height(bar_h);
    let centered_glass = container(glass_capsule)
        .width(layout.bounds.width)
        .height(stage_h)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);
    let controls = container(items)
        .center_x(Length::Fill)
        .center_y(Length::Fill);
    let dock = container(stack![centered_glass, controls])
        .width(layout.bounds.width)
        .height(stage_h);
    opaque(dock)
}

struct DockGlass(RealDockRefractPrimitive);

impl DockGlass {
    fn new(layout: &DockLayout, m: &MotionState, p: PeekPalette) -> Self {
        let mid = layout.bar_height * 0.5;
        let slot = m.dock_lens_slot.value;
        let x = layout.sample(&layout.centers, slot);
        let sampled_r = layout.sample(&layout.widths, slot) * 0.5;
        let rx = sampled_r.min(mid + 4.0);
        let ry = sampled_r.min(mid - 3.0);
        let glow = layout.sample(&layout.centers, m.dock_glow_slot);
        Self(RealDockRefractPrimitive {
            slot: 0,
            radius: mid,
            bevel: 14.0,
            refract: 13.5,
            dispersion: 0.14,
            opacity: (1.0 - m.dock_retract.value).clamp(0.0, 1.0),
            is_light: p.is_light,
            tint: [p.dock_tint.r, p.dock_tint.g, p.dock_tint.b, p.dock_tint.a],
            accent: [p.accent.r, p.accent.g, p.accent.b, 0.55],
            lens: [x, rx, ry, m.dock_lens_lift],
            glow: [glow, mid, 54.0, m.dock_glow],
            light: [glow, mid, 42.0, m.dock_light],
        })
    }
}

impl shader::Program<Message> for DockGlass {
    type State = ();
    type Primitive = RealDockRefractPrimitive;

    fn draw(&self, _: &(), _: iced::mouse::Cursor, _: Rectangle) -> Self::Primitive {
        self.0
    }
}
