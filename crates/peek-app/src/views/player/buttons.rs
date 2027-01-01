//! Shared HUD control primitives with `f:\embyplayer\lib\src\features\player\presentation\playback_controls.dart`
//! parity: `_ControlIconButton` (1059-1129), the prominent play button (1079-1103) and
//! `_RateButton` (1131-1180). All colours are pre-multiplied by the HUD fade progress `t`.

use iced::widget::{button, container, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Vector};

use crate::icons::{icon, Icon};
use crate::messages::Message;
use crate::theme::FONT_MONO;
use crate::widgets::controls::hud_tooltip;
use crate::widgets::hover_button::PeekHoverButton;

use super::hud::fade;

/// Spotlight Gold (`AppColors.spotlight`).
pub const SPOTLIGHT: Color = Color::from_rgb8(0xE2, 0xBD, 0x72);
pub const SPOTLIGHT_LIGHT: Color = Color::from_rgb8(0xFF, 0xD2, 0x7D);
pub const ON_SPOTLIGHT: Color = Color::from_rgb8(0x19, 0x14, 0x0B);
/// Top-bar caption tint (`controls.dart:463`).
pub const CAPTION: Color = Color::from_rgb8(0xB7, 0xBB, 0xC4);
/// `AppColors.playerChromeScrim`.
pub const CHROME_SCRIM: Color = Color::from_rgb8(0x07, 0x08, 0x10);

pub const WHITE: Color = Color::WHITE;
pub const TEXT_SECONDARY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.85);
pub const TEXT_TERTIARY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.65);

/// Icon hit-box (`IconButton(visualDensity: compact)` ≈ 36px around a 20px glyph).
pub const ICON_BTN: f32 = 36.0;

/// Rate steps offered by the rate pill (`_RateButton._rates`).
pub const RATES: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// Inserts hair spaces so a mono label reads with the original's letter spacing
/// (`letterSpacing: 0.6–0.8` at 9px, which iced's `text` cannot express directly).
pub fn tracked(label: &str) -> String {
    let mut out = String::with_capacity(label.len() * 3);
    for (i, ch) in label.chars().enumerate() {
        if i > 0 {
            out.push('\u{200A}');
        }
        out.push(ch);
    }
    out
}

/// `'{rate}x'` the way Dart renders the step list: integral steps keep one decimal (`'1.0x'`,
/// `'2.0x'`), fractional steps print shortest (`'1.25x'`, `'0.75x'`).
pub fn rate_label(speed: f64) -> String {
    if (speed - speed.round()).abs() < 1e-9 {
        format!("{speed:.1}x")
    } else {
        format!("{speed}x")
    }
}

/// Transparent 36px icon button: `white` glyph, `white@12%` hover wash, magnetic drift ≤3.5px,
/// hover `1.04×` / press `0.94×`, keycap tooltip after 350ms.
pub fn hud_icon_button<'a>(
    kind: Icon,
    label: impl Into<String>,
    key: Option<&'static str>,
    on_press: Message,
    t: f32,
    active: bool,
) -> Element<'a, Message> {
    let tint = fade(if active { SPOTLIGHT_LIGHT } else { WHITE }, t);
    let btn = PeekHoverButton::new(
        button(
            container(icon(kind, 20.0, tint))
                .width(Length::Fixed(ICON_BTN))
                .height(Length::Fixed(ICON_BTN))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .on_press(on_press)
        .padding(0)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
                Color::from_rgba(1.0, 1.0, 1.0, 0.12 * t)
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
    hud_tooltip(btn, label.into(), key)
}

/// Disabled counterpart (`onPressed: null`): 38% glyph, no hover, tooltip kept for discoverability.
pub fn hud_icon_button_disabled<'a>(
    kind: Icon,
    label: impl Into<String>,
    key: Option<&'static str>,
    t: f32,
) -> Element<'a, Message> {
    let btn = container(icon(kind, 20.0, fade(Color::from_rgba(1.0, 1.0, 1.0, 0.38), t)))
        .width(Length::Fixed(ICON_BTN))
        .height(Length::Fixed(ICON_BTN))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);
    hud_tooltip(btn, label.into(), key)
}

/// Prominent play/pause: 24px glyph on a 42px Spotlight Gold circle with the `spotlight@45%`
/// 18px ambient glow; hover `1.05×` / press `0.92×`, magnetic drift ≤5px.
pub fn prominent_play_button(paused: bool, t: f32) -> Element<'static, Message> {
    let glow = Color {
        a: 0.45 * t,
        ..SPOTLIGHT
    };
    let btn = PeekHoverButton::new(
        button(
            container(icon(if paused { Icon::Play } else { Icon::Pause }, 24.0, ON_SPOTLIGHT))
                .width(Length::Fixed(42.0))
                .height(Length::Fixed(42.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .on_press(Message::PlayerTogglePause)
        .padding(0)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if matches!(status, button::Status::Pressed) {
                SPOTLIGHT_LIGHT
            } else {
                SPOTLIGHT
            })),
            border: Border {
                radius: 21.0.into(),
                ..Default::default()
            },
            shadow: Shadow {
                color: glow,
                offset: Vector::ZERO,
                blur_radius: 18.0,
            },
            ..Default::default()
        }),
    )
    .scales(1.05, 0.92)
    .magnetic(5.0);
    hud_tooltip(
        btn,
        if paused { "播放" } else { "暂停" }.to_string(),
        Some("Space"),
    )
}

/// `_RateButton`: `white@8%` pill with a 0.8px `white@14%` rim and a 10/600 mono `'{rate}x'`.
pub fn rate_pill(speed: f64, open: bool, t: f32) -> Element<'static, Message> {
    let fill = if open {
        Color::from_rgba(1.0, 1.0, 1.0, 0.18 * t)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.08 * t)
    };
    let btn = PeekHoverButton::new(
        button(
            container(text(rate_label(speed)).size(10).font(FONT_MONO).color(fade(WHITE, t)))
                .padding([4.0, 8.0])
                .style(move |_| container::Style {
                    background: Some(Background::Color(fill)),
                    border: Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.14 * t),
                        width: 0.8,
                        radius: 99.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(Message::PlayerTogglePopover(crate::messages::PlayerPopover::Speed))
        .padding([0.0, 3.0])
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        }),
    )
    .magnetic(3.0);
    hud_tooltip(btn, "播放速度".to_string(), None)
}

/// Three-level volume glyph (`_volumeIcon`): off ≤0, down <45, up otherwise.
pub fn volume_icon(volume: f64) -> Icon {
    if volume <= 0.0 {
        Icon::Mute
    } else if volume < 45.0 {
        Icon::VolumeLow
    } else {
        Icon::Volume
    }
}

/// `m:ss` / `h:mm:ss` (`_time`, `controls.dart:1501-1510`): minutes are not zero-padded.
pub fn format_player_time(ms: u64) -> String {
    let total_sec = ms / 1000;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_time_matches_original_format() {
        assert_eq!(format_player_time(0), "0:00");
        assert_eq!(format_player_time(42_000), "0:42");
        assert_eq!(format_player_time(754_000), "12:34");
        assert_eq!(format_player_time(3_600_000), "1:00:00");
        assert_eq!(format_player_time(9_377_000), "2:36:17");
    }

    #[test]
    fn volume_glyph_switches_at_zero_and_forty_five() {
        assert_eq!(volume_icon(0.0), Icon::Mute);
        assert_eq!(volume_icon(44.0), Icon::VolumeLow);
        assert_eq!(volume_icon(45.0), Icon::Volume);
    }

    #[test]
    fn rate_label_matches_dart_double_rendering() {
        assert_eq!(rate_label(1.0), "1.0x");
        assert_eq!(rate_label(2.0), "2.0x");
        assert_eq!(rate_label(0.5), "0.5x");
        assert_eq!(rate_label(0.75), "0.75x");
        assert_eq!(rate_label(1.25), "1.25x");
        assert_eq!(rate_label(1.5), "1.5x");
    }

    #[test]
    fn tracked_inserts_hair_spaces_between_glyphs_only() {
        assert_eq!(tracked("AB"), "A\u{200A}B");
        assert_eq!(tracked("A"), "A");
        assert!(!tracked("DIRECT PLAY").starts_with('\u{200A}'));
    }
}
