//! Exact PEeK design tokens aligned with `f:\embyplayer\DESIGN.md` and the
//! approved **M3 · 莫兰迪浅雾鼠尾草** (default light Morandi palette).
//! Retains `ChampagneCinema` & `MonochromeCinema` dark presets for backwards compatibility.

use iced::font::{Family, Font, Weight};
use iced::gradient::Linear;
use iced::{Background, Border, Color, Radians, Shadow, Vector};
use peek_domain::AppThemePreset;

// Concentric shape hierarchy
#[allow(dead_code)]
pub const RADIUS_MICRO: f32 = 6.0;
pub const RADIUS_BADGE: f32 = 8.0;
#[allow(dead_code)]
pub const RADIUS_BUTTON: f32 = 10.0;
pub const RADIUS_INPUT: f32 = 12.0;
pub const RADIUS_MENU: f32 = 14.0;
pub const RADIUS_CARD: f32 = 16.0;
pub const RADIUS_STAGE: f32 = 24.0;
pub const RADIUS_CAPSULE: f32 = 28.0;
pub const RADIUS_ALERT: f32 = 38.0; // 14px inset + 24px 48px-pill radius
pub const RADIUS_WINDOW: f32 = RADIUS_CAPSULE;
pub const RADIUS_DOCK_INNER: f32 = 22.0; // 28px outer - 6px padding

// Page width guides
pub const BROWSE_MAX_WIDTH: f32 = 2200.0;
pub const DETAIL_MAX_WIDTH: f32 = 1240.0;
pub const OPERATE_MAX_WIDTH: f32 = 960.0;

// Native Windows 11 typography (`DESIGN.md`)
pub const FONT_DISPLAY: Font = Font {
    family: Family::Name("Segoe UI Variable Display"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};
pub const FONT_BODY: Font = Font {
    family: Family::Name("Segoe UI Variable Text"),
    ..Font::DEFAULT
};
pub const FONT_MONO: Font = Font {
    family: Family::Name("Cascadia Mono"),
    ..Font::DEFAULT
};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct PeekPalette {
    /// Local presentation alpha, independent of the ambient GPU scene.
    pub opacity: f32,
    pub is_light: bool,
    pub canvas: Color,
    pub canvas_lift: Color,
    pub search_surface: Color,
    pub tonal_surface: Color,
    pub tonal_surface_elevated: Color,
    pub tonal_border: Color,
    pub surface_low: Color,
    pub surface: Color,
    pub surface_high: Color,
    pub outline: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_light: Color,
    pub on_accent: Color,
    pub accent_soft: Color,
    pub projector_sky: Color,
    pub glow_blue: Color,
    pub rating_gold: Color,
    pub favorite_rose: Color,
    pub warning: Color,
    pub success: Color,
    pub danger: Color,
    pub glass_tint: Color,
    pub dock_tint: Color,
    pub scrim_rgb: [f32; 3],
    pub scrim_top_alpha: f32,
    pub scrim_bottom_alpha: f32,
    pub menu_top: Color,
    pub menu_bottom: Color,
    pub shadow_color: Color,
    pub card_badge_bg: Color,
    pub track_bg: Color,
}

impl PeekPalette {
    pub fn faded(mut self, opacity: f32) -> Self {
        let opacity = opacity.clamp(0.0, 1.0);
        self.opacity *= opacity;
        macro_rules! fade {
            ($($field:ident),* $(,)?) => { $(self.$field.a *= opacity;)* };
        }
        fade!(canvas, canvas_lift, search_surface, tonal_surface, tonal_surface_elevated,
            tonal_border, surface_low, surface, surface_high, outline, text_primary,
            text_secondary, text_muted, accent, accent_light, on_accent, accent_soft,
            projector_sky, glow_blue, rating_gold, favorite_rose, warning, success,
            danger, glass_tint, dock_tint, menu_top, menu_bottom, shadow_color,
            card_badge_bg, track_bg);
        self.scrim_top_alpha *= opacity;
        self.scrim_bottom_alpha *= opacity;
        self
    }

    pub fn for_preset(preset: AppThemePreset) -> Self {
        match preset {
            // Approved M3 · 莫兰迪浅雾鼠尾草 (bright airy linen + deep sage)
            AppThemePreset::MorandiLightSage => Self {
                opacity: 1.0,
                is_light: true,
                canvas: Color::from_rgb8(0xE7, 0xE3, 0xDC),
                canvas_lift: Color::from_rgb8(0xF3, 0xF0, 0xEA),
                search_surface: Color::from_rgb8(0xEF, 0xEC, 0xE6),
                tonal_surface: Color::from_rgba(1.0, 1.0, 1.0, 0.58),
                tonal_surface_elevated: Color::from_rgba(1.0, 1.0, 1.0, 0.78),
                tonal_border: Color::from_rgba(0.18, 0.20, 0.22, 0.11),
                surface_low: Color::from_rgba(1.0, 1.0, 1.0, 0.62),
                surface: Color::from_rgba(1.0, 1.0, 1.0, 0.78),
                surface_high: Color::from_rgba(1.0, 1.0, 1.0, 0.90),
                outline: Color::from_rgba(0.18, 0.20, 0.22, 0.18),
                text_primary: Color::from_rgb8(0x28, 0x2D, 0x32),
                text_secondary: Color::from_rgba(0.157, 0.176, 0.196, 0.82),
                text_muted: Color::from_rgba(0.243, 0.267, 0.282, 0.86),
                accent: Color::from_rgb8(0x6A, 0x7E, 0x71),
                accent_light: Color::from_rgb8(0x45, 0x5A, 0x4D),
                on_accent: Color::from_rgb8(0xF8, 0xF6, 0xF2),
                accent_soft: Color::from_rgba(0.416, 0.494, 0.443, 0.18),
                projector_sky: Color::from_rgb8(0x5E, 0x79, 0x91),
                glow_blue: Color::from_rgb8(0x8C, 0xA5, 0x94),
                rating_gold: Color::from_rgb8(0x9B, 0x7B, 0x49),
                favorite_rose: Color::from_rgb8(0xAD, 0x6D, 0x75),
                warning: Color::from_rgb8(0xA6, 0x7B, 0x3E),
                success: Color::from_rgb8(0x3E, 0x6D, 0x56),
                danger: Color::from_rgb8(0x9E, 0x4E, 0x4E),
                glass_tint: Color::from_rgba(0.985, 0.980, 0.968, 0.27),
                dock_tint: Color::from_rgba(0.975, 0.968, 0.952, 0.28),
                scrim_rgb: [0.906, 0.890, 0.863],
                scrim_top_alpha: 0.64,
                scrim_bottom_alpha: 0.26,
                menu_top: Color::from_rgba(0.98, 0.973, 0.957, 0.96),
                menu_bottom: Color::from_rgba(0.933, 0.918, 0.890, 0.98),
                shadow_color: Color::from_rgba(0.16, 0.15, 0.13, 0.18),
                card_badge_bg: Color::from_rgba(0.973, 0.965, 0.949, 0.88),
                track_bg: Color::from_rgba(0.18, 0.20, 0.22, 0.34),
            },
            AppThemePreset::ChampagneCinema => Self {
                opacity: 1.0,
                is_light: false,
                canvas: Color::from_rgb8(0x23, 0x28, 0x30), // M1 Morandi Mist Blue-Slate (dark companion)
                canvas_lift: Color::from_rgb8(0x2F, 0x35, 0x40),
                search_surface: Color::from_rgb8(0x2B, 0x31, 0x3B),
                tonal_surface: Color::from_rgba(0.957, 0.941, 0.918, 0.10),
                tonal_surface_elevated: Color::from_rgba(0.957, 0.941, 0.918, 0.15),
                tonal_border: Color::from_rgba(0.957, 0.941, 0.918, 0.17),
                surface_low: Color::from_rgba(0.957, 0.941, 0.918, 0.14),
                surface: Color::from_rgba(0.957, 0.941, 0.918, 0.20),
                surface_high: Color::from_rgba(0.957, 0.941, 0.918, 0.27),
                outline: Color::from_rgba(0.957, 0.941, 0.918, 0.34),
                text_primary: Color::from_rgb8(0xF5, 0xF2, 0xEC),
                text_secondary: Color::from_rgba(0.949, 0.933, 0.906, 0.92),
                text_muted: Color::from_rgba(0.940, 0.924, 0.896, 0.88),
                accent: Color::from_rgb8(0xD8, 0xBF, 0xA0),
                accent_light: Color::from_rgb8(0xE7, 0xD3, 0xBA),
                on_accent: Color::from_rgb8(0x24, 0x1F, 0x19),
                accent_soft: Color::from_rgba(0.847, 0.749, 0.627, 0.24),
                projector_sky: Color::from_rgb8(0xC6, 0xDD, 0xEC),
                glow_blue: Color::from_rgb8(0x9A, 0xB0, 0xBF),
                rating_gold: Color::from_rgb8(0xDE, 0xC5, 0x9A),
                favorite_rose: Color::from_rgb8(0xCE, 0x9A, 0xA0),
                warning: Color::from_rgb8(0xF2, 0xD6, 0xA6),
                success: Color::from_rgb8(0xBC, 0xE6, 0xD0),
                danger: Color::from_rgb8(0xF7, 0xCE, 0xCE),
                glass_tint: Color::from_rgba(0.165, 0.188, 0.227, 0.24),
                dock_tint: Color::from_rgba(0.149, 0.173, 0.212, 0.26),
                scrim_rgb: [0.137, 0.157, 0.188],
                scrim_top_alpha: 0.68,
                scrim_bottom_alpha: 0.28,
                menu_top: Color::from_rgba(0.196, 0.220, 0.259, 0.94),
                menu_bottom: Color::from_rgba(0.133, 0.153, 0.184, 0.97),
                shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.42),
                card_badge_bg: Color::from_rgba(0.10, 0.12, 0.15, 0.72),
                track_bg: Color::from_rgba(0.957, 0.941, 0.918, 0.20),
            },
            AppThemePreset::MonochromeCinema => Self {
                opacity: 1.0,
                is_light: false,
                canvas: Color::from_rgb8(0x2B, 0x28, 0x26), // M2 Morandi Oatmeal & Clay
                canvas_lift: Color::from_rgb8(0x38, 0x34, 0x31),
                search_surface: Color::from_rgb8(0x33, 0x2F, 0x2D),
                tonal_surface: Color::from_rgba(0.969, 0.945, 0.914, 0.105),
                tonal_surface_elevated: Color::from_rgba(0.969, 0.945, 0.914, 0.16),
                tonal_border: Color::from_rgba(0.969, 0.945, 0.914, 0.18),
                surface_low: Color::from_rgba(0.969, 0.945, 0.914, 0.15),
                surface: Color::from_rgba(0.969, 0.945, 0.914, 0.21),
                surface_high: Color::from_rgba(0.969, 0.945, 0.914, 0.28),
                outline: Color::from_rgba(0.969, 0.945, 0.914, 0.34),
                text_primary: Color::from_rgb8(0xF7, 0xF2, 0xEB),
                text_secondary: Color::from_rgba(0.957, 0.929, 0.894, 0.92),
                text_muted: Color::from_rgba(0.940, 0.910, 0.878, 0.88),
                accent: Color::from_rgb8(0xD9, 0xB4, 0x9C),
                accent_light: Color::from_rgb8(0xE8, 0xC9, 0xB5),
                on_accent: Color::from_rgb8(0x24, 0x1C, 0x17),
                accent_soft: Color::from_rgba(0.851, 0.706, 0.612, 0.25),
                projector_sky: Color::from_rgb8(0xCE, 0xDC, 0xCB),
                glow_blue: Color::from_rgb8(0xA8, 0xB3, 0xA2),
                rating_gold: Color::from_rgb8(0xDF, 0xC3, 0x9B),
                favorite_rose: Color::from_rgb8(0xD2, 0x9C, 0xA2),
                warning: Color::from_rgb8(0xF2, 0xD6, 0xA6),
                success: Color::from_rgb8(0xC2, 0xE5, 0xCE),
                danger: Color::from_rgb8(0xF7, 0xCE, 0xCE),
                glass_tint: Color::from_rgba(0.204, 0.184, 0.173, 0.25),
                dock_tint: Color::from_rgba(0.188, 0.169, 0.157, 0.26),
                scrim_rgb: [0.169, 0.157, 0.149],
                scrim_top_alpha: 0.68,
                scrim_bottom_alpha: 0.28,
                menu_top: Color::from_rgba(0.235, 0.212, 0.196, 0.94),
                menu_bottom: Color::from_rgba(0.165, 0.149, 0.137, 0.97),
                shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.42),
                card_badge_bg: Color::from_rgba(0.12, 0.11, 0.10, 0.72),
                track_bg: Color::from_rgba(0.969, 0.945, 0.914, 0.20),
            },
        }
    }

    pub fn iced_theme(self) -> iced::Theme {
        if self.is_light {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }

    /// Immersive player HUD palette (`f:\embyplayer\lib\src\core\presentation\app_theme.dart`):
    /// pure-black canvas, Spotlight Gold `#E2BD72`, projector sky `#7BB8F0` and the
    /// `#070810` chrome scrim. The HUD never follows the browsing theme.
    pub fn cinema() -> Self {
        let white = |a: f32| Color::from_rgba(1.0, 1.0, 1.0, a);
        Self {
            opacity: 1.0,
            is_light: false,
            canvas: Color::from_rgb8(0x0B, 0x0D, 0x12),
            canvas_lift: Color::from_rgb8(0x17, 0x1B, 0x26),
            search_surface: Color::from_rgb8(0x17, 0x1B, 0x26),
            tonal_surface: white(0.08),
            tonal_surface_elevated: white(0.12),
            tonal_border: white(0.14),
            surface_low: white(0.12),
            surface: white(0.20),
            surface_high: white(0.28),
            outline: white(0.22),
            text_primary: Color::WHITE,
            text_secondary: white(0.85),
            text_muted: white(0.65),
            accent: Color::from_rgb8(0xE2, 0xBD, 0x72),
            accent_light: Color::from_rgb8(0xFF, 0xD2, 0x7D),
            on_accent: Color::from_rgb8(0x19, 0x14, 0x0B),
            accent_soft: Color::from_rgba(0.886, 0.741, 0.447, 0.16),
            projector_sky: Color::from_rgb8(0x7B, 0xB8, 0xF0),
            glow_blue: Color::from_rgb8(0x5E, 0x9E, 0xE0),
            rating_gold: Color::from_rgb8(0xE2, 0xBD, 0x72),
            favorite_rose: Color::from_rgb8(0xFB, 0x71, 0x85),
            warning: Color::from_rgb8(0xD9, 0xB4, 0x82),
            success: Color::from_rgb8(0x34, 0xD3, 0x99),
            danger: Color::from_rgb8(0xFB, 0x71, 0x85),
            glass_tint: Color::from_rgba(0.043, 0.051, 0.071, 0.26),
            dock_tint: Color::from_rgba(0.043, 0.051, 0.071, 0.26),
            scrim_rgb: [0.027, 0.031, 0.063],
            scrim_top_alpha: 0.80,
            scrim_bottom_alpha: 0.40,
            menu_top: Color::from_rgba(0.106, 0.125, 0.165, 0.94),
            menu_bottom: Color::from_rgba(0.059, 0.067, 0.094, 0.97),
            shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.42),
            card_badge_bg: Color::from_rgba(0.059, 0.067, 0.094, 0.90),
            track_bg: white(0.14),
        }
    }

    pub fn tab_ambient_pair(self, tab_idx: usize, poster_accent: Option<[f32; 3]>) -> ([f32; 3], [f32; 3]) {
        if self.is_light {
            // Soft Morandi sage + warm linen-apricot washes
            let base = match tab_idx {
                0 => ([0.55, 0.65, 0.58], [0.81, 0.70, 0.60]),
                1 => ([0.58, 0.66, 0.73], [0.80, 0.74, 0.66]),
                2 => ([0.77, 0.64, 0.66], [0.82, 0.75, 0.66]),
                3 => ([0.62, 0.66, 0.74], [0.64, 0.71, 0.66]),
                4 => ([0.66, 0.71, 0.64], [0.76, 0.72, 0.66]),
                _ => ([0.64, 0.68, 0.70], [0.74, 0.70, 0.65]),
            };
            if let Some(rgb) = poster_accent {
                // Desaturate poster accent toward linen sage so light theme stays cohesive
                let avg = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
                let soft = [
                    (rgb[0] * 0.45 + avg * 0.35 + 0.20).clamp(0.35, 0.88),
                    (rgb[1] * 0.45 + avg * 0.35 + 0.20).clamp(0.35, 0.88),
                    (rgb[2] * 0.45 + avg * 0.35 + 0.20).clamp(0.35, 0.88),
                ];
                return (soft, base.1);
            }
            return base;
        }
        let default = match tab_idx {
            0 => ([0.85, 0.75, 0.63], [0.60, 0.69, 0.75]),
            1 => ([0.60, 0.69, 0.75], [0.72, 0.65, 0.58]),
            2 => ([0.81, 0.60, 0.63], [0.60, 0.69, 0.75]),
            3 => ([0.65, 0.70, 0.64], [0.75, 0.68, 0.62]),
            _ => ([0.62, 0.71, 0.66], [0.60, 0.69, 0.75]),
        };
        if let Some(rgb) = poster_accent {
            (rgb, default.1)
        } else {
            default
        }
    }
}

/// L1 plain translucent panel (zero dark interior BoxShadow, zero blur).
pub fn panel_style(p: PeekPalette, radius: f32) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(p.tonal_surface)),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// L1 lifted stage panel for Hero cards / detail headers.
pub fn stage_panel_style(p: PeekPalette, ambient: [f32; 3]) -> iced::widget::container::Style {
    let grad = if p.is_light {
        Linear::new(Radians(1.1))
            .add_stop(0.0, Color::from_rgba(0.973, 0.961, 0.941, 0.88))
            .add_stop(0.55, Color::from_rgba(0.922, 0.910, 0.882, 0.76))
            .add_stop(1.0, Color::from_rgba(ambient[0], ambient[1], ambient[2], 0.34))
    } else {
        Linear::new(Radians(0.55))
            .add_stop(0.0, Color::from_rgba(ambient[0] * 0.45, ambient[1] * 0.45, ambient[2] * 0.45, 0.34))
            .add_stop(0.45, Color::from_rgba(p.canvas_lift.r, p.canvas_lift.g, p.canvas_lift.b, 0.78))
            .add_stop(1.0, Color::from_rgba(p.canvas.r, p.canvas.g, p.canvas.b, 0.90))
    };
    iced::widget::container::Style {
        background: Some(Background::Gradient(grad.into())),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: RADIUS_STAGE.into(),
        },
        ..Default::default()
    }
}

/// Scheme B solid translucent gradient panel (menus, dialogs, snackbars, search dropdown).
pub fn smoked_panel_style(p: PeekPalette, radius: f32) -> iced::widget::container::Style {
    let grad = Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, p.menu_top)
        .add_stop(1.0, p.menu_bottom);
    iced::widget::container::Style {
        background: Some(Background::Gradient(grad.into())),
        border: Border {
            color: if p.is_light {
                Color::from_rgba(0.18, 0.20, 0.22, 0.14 * p.opacity)
            } else {
                Color::from_rgba(0.957, 0.941, 0.918, 0.20 * p.opacity)
            },
            width: 1.0,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: p.shadow_color,
            offset: Vector::new(0.0, 12.0),
            blur_radius: 28.0,
        },
        ..Default::default()
    }
}

/// Micro quality / status badge (`4K`, `HDR`, rating).
pub fn badge_style(bg: Color, border_color: Color, radius: f32) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// Solid primary CTA (Single Spotlight Rule: max 1 per viewport).
pub fn primary_cta_style(
    p: PeekPalette,
    radius: f32,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |_, status| {
        let hovered = matches!(status, iced::widget::button::Status::Hovered);
        let pressed = matches!(status, iced::widget::button::Status::Pressed);
        let bg = if pressed {
            Color { a: 0.88 * p.opacity, ..p.accent }
        } else if hovered {
            p.accent_light
        } else {
            p.accent
        };
        iced::widget::button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.on_accent,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
            shadow: Shadow {
                color: Color { a: (if hovered { 0.28 } else { 0.16 }) * p.opacity, ..p.accent },
                offset: Vector::new(0.0, 5.0),
                blur_radius: if hovered { 18.0 } else { 12.0 },
            },
            ..Default::default()
        }
    }
}

/// Morandi-toned slider for card sizing controls.
pub fn slider_style(
    p: PeekPalette,
) -> impl Fn(&iced::Theme, iced::widget::slider::Status) -> iced::widget::slider::Style {
    move |_, status| {
        let active = matches!(
            status,
            iced::widget::slider::Status::Hovered | iced::widget::slider::Status::Dragged
        );
        iced::widget::slider::Style {
            rail: iced::widget::slider::Rail {
                backgrounds: (
                    Background::Color(if active { p.accent_light } else { p.accent }),
                    Background::Color(p.track_bg),
                ),
                width: 4.0,
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
            },
            handle: iced::widget::slider::Handle {
                shape: iced::widget::slider::HandleShape::Circle { radius: 6.5 },
                background: Background::Color(Color { a: p.opacity, ..Color::WHITE }),
                border_width: if active { 2.0 } else { 1.3 },
                border_color: if active {
                    p.accent
                } else if p.is_light {
                    Color { a: 0.60 * p.opacity, ..p.accent }
                } else {
                    Color { a: 0.55 * p.opacity, ..p.outline }
                },
            },
        }
    }
}

/// Translucent glass/tonal pill button (secondary / filter / toggle chips).
pub fn pill_button_style(
    p: PeekPalette,
    active: bool,
    radius: f32,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |_, status| {
        let hovered = matches!(status, iced::widget::button::Status::Hovered);
        let bg = if active {
            if hovered {
                Color { a: 0.28 * p.opacity, ..p.accent }
            } else {
                p.accent_soft
            }
        } else if hovered {
            p.surface
        } else {
            p.tonal_surface
        };
        let border_color = if active {
            Color { a: 0.52 * p.opacity, ..p.accent }
        } else if hovered {
            p.outline
        } else {
            p.tonal_border
        };
        iced::widget::button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                if p.is_light {
                    p.accent_light
                } else {
                    p.text_primary
                }
            } else if hovered {
                p.text_primary
            } else if p.is_light {
                p.text_secondary
            } else {
                p.text_primary
            },
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

/// Dock destination slot button — transparent at rest so the live WGSL lens glides behind it.
pub fn dock_item_style(
    p: PeekPalette,
    active: bool,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |_, status| {
        let hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        let bg = if active {
            Color::TRANSPARENT
        } else if hovered {
            p.tonal_surface
        } else {
            Color::TRANSPARENT
        };
        iced::widget::button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                p.accent_light
            } else if hovered {
                p.text_primary
            } else {
                p.text_secondary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: RADIUS_DOCK_INNER.into(),
            },
            ..Default::default()
        }
    }
}

/// Circular frosted medallion arrow (`‹` / `›`) for horizontal poster rails.
#[allow(dead_code)]
pub fn rail_arrow_style(
    p: PeekPalette,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |_, status| {
        let hovered = matches!(status, iced::widget::button::Status::Hovered);
        let disabled = matches!(status, iced::widget::button::Status::Disabled);
        let (bg, border_color) = if disabled {
            (
                Color::from_rgba(1.0, 1.0, 1.0, if p.is_light { 0.24 } else { 0.03 }),
                Color { a: p.tonal_border.a * 0.55, ..p.tonal_border },
            )
        } else if p.is_light {
            (
                Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.92 } else { 0.56 }),
                Color::from_rgba(0.18, 0.20, 0.22, if hovered { 0.16 } else { 0.09 }),
            )
        } else {
            (
                Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.20 } else { 0.08 }),
                Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.24 } else { 0.12 }),
            )
        };
        iced::widget::button::Style {
            background: Some(Background::Color(bg)),
            text_color: if disabled {
                Color { a: 0.40, ..p.text_muted }
            } else if hovered {
                p.accent_light
            } else {
                p.text_primary
            },
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 15.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Clean transparent poster card button; hover emphasis sits on the lifted artwork rim.
/// `follow_t` is the trailing card hover progress (0..1), so the fill glides in with the
/// shadow instead of snapping on `Status::Hovered`.
pub fn poster_button_style(
    p: PeekPalette,
    follow_t: f32,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    let t = follow_t.clamp(0.0, 1.0);
    let hover_bg = if p.is_light {
        Color::from_rgba(1.0, 1.0, 1.0, 0.36)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.05)
    };
    move |_, _status| iced::widget::button::Style {
        background: Some(Background::Color(Color {
            a: hover_bg.a * t,
            ..hover_bg
        })),
        border: Border {
            color: Color {
                a: p.tonal_border.a * t,
                ..p.tonal_border
            },
            width: 1.0,
            radius: RADIUS_CARD.into(),
        },
        ..Default::default()
    }
}

/// Borderless, transparent `text_input` for use inside a glass capsule (the capsule is the
/// surface); used by the top-bar search box.
pub fn bare_input_style(p: PeekPalette) -> iced::widget::text_input::Style {
    iced::widget::text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            width: 0.0,
            radius: RADIUS_BADGE.into(),
            ..Default::default()
        },
        icon: p.text_muted,
        placeholder: p.text_secondary,
        value: p.text_primary,
        selection: p.accent_soft,
    }
}

/// Palette-matched text input (`Search`, `Login`, `Library` filters).
pub fn input_style(
    p: PeekPalette,
) -> impl Fn(&iced::Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    use iced::widget::text_input::{Status, Style};
    move |_, status| {
        let focused = matches!(status, Status::Focused { .. });
        let hovered = matches!(status, Status::Hovered);
        Style {
            background: Background::Color(if p.is_light {
                Color::from_rgba(1.0, 1.0, 1.0, (if focused { 0.88 } else { 0.62 }) * p.opacity)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, (if focused { 0.12 } else { 0.08 }) * p.opacity)
            }),
            border: Border {
                color: if focused {
                    p.accent
                } else if hovered {
                    p.outline
                } else {
                    p.tonal_border
                },
                width: if focused { 1.5 } else { 1.0 },
                radius: RADIUS_INPUT.into(),
            },
            icon: p.text_muted,
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: p.accent_soft,
        }
    }
}

/// Palette-matched `pick_list` field matching `input_style`.
pub fn pick_list_style(
    p: PeekPalette,
) -> impl Fn(&iced::Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::{Status, Style};
    move |_, status| {
        let opened = matches!(status, Status::Opened { .. });
        let hovered = matches!(status, Status::Hovered);
        Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: if opened || hovered {
                p.accent_light
            } else {
                p.text_secondary
            },
            background: Background::Color(if p.is_light {
                Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if opened {
                        0.90
                    } else if hovered {
                        0.80
                    } else {
                        0.62
                    } * p.opacity,
                )
            } else {
                Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if opened {
                        0.15
                    } else if hovered {
                        0.12
                    } else {
                        0.08
                    } * p.opacity,
                )
            }),
            border: Border {
                color: if opened {
                    p.accent
                } else if hovered {
                    p.outline
                } else {
                    p.tonal_border
                },
                width: if opened { 1.5 } else { 1.0 },
                radius: RADIUS_INPUT.into(),
            },
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    fn assert_transparent(background: Option<Background>) {
        if let Some(background) = background {
            let Background::Color(color) = background else { panic!("expected a color background") };
            assert_eq!(color.a, 0.0);
        }
    }

    #[test]
    fn faded_controls_have_no_residual_fills_borders_text_or_shadows() {
        for preset in [AppThemePreset::MorandiLightSage, AppThemePreset::ChampagneCinema, AppThemePreset::MonochromeCinema] {
            let p = PeekPalette::for_preset(preset).faded(0.0);
            let theme = p.iced_theme();
            let panel = smoked_panel_style(p, RADIUS_CARD);
            assert_eq!(panel.border.color.a, 0.0);
            assert_eq!(panel.shadow.color.a, 0.0);
            assert_eq!(p.menu_top.a, 0.0);
            assert_eq!(p.menu_bottom.a, 0.0);
            for status in [iced::widget::button::Status::Active, iced::widget::button::Status::Hovered, iced::widget::button::Status::Pressed] {
                for style in [primary_cta_style(p, RADIUS_CAPSULE)(&theme, status),
                    pill_button_style(p, true, RADIUS_INPUT)(&theme, status),
                    pill_button_style(p, false, RADIUS_INPUT)(&theme, status)] {
                    assert_transparent(style.background);
                    assert_eq!(style.border.color.a, 0.0);
                    assert_eq!(style.shadow.color.a, 0.0);
                    assert_eq!(style.text_color.a, 0.0);
                }
            }
            for status in [iced::widget::pick_list::Status::Active, iced::widget::pick_list::Status::Hovered,
                iced::widget::pick_list::Status::Opened { is_hovered: true }] {
                let style = pick_list_style(p)(&theme, status);
                assert_transparent(Some(style.background));
                assert_eq!(style.border.color.a, 0.0);
                assert_eq!(style.text_color.a, 0.0);
            }
        }
    }
}
