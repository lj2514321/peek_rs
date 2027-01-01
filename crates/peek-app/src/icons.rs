//! Lightweight embedded SVG vector icons (Material Symbols Rounded geometry).
//! Uses `iced::widget::svg` with dynamic tinting via `PeekPalette`—zero ASCII/Unicode fallbacks.

use iced::widget::svg::{self, Handle};
use iced::{Color, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Home,
    Library,
    Heart,
    HeartFilled,
    People,
    Folder,
    Settings,
    Search,
    Back,
    ChevronLeft,
    ChevronRight,
    Check,
    Close,
    Minimize,
    Maximize,
    Keyboard,
    Refresh,
    More,
    Volume,
    Mute,
    Fullscreen,
    ExitFullscreen,
    Diagnostics,
    Audio,
    Subtitles,
    Speed,
    History,
    Trash,
    Plus,
    Filter,
    Sort,
    SelectAll,
    QrCode,
    Info,
    Alert,
    Palette,
    Account,
    // Player HUD (Material Symbols Rounded parity with f:\embyplayer playback_controls.dart)
    ArrowBack,
    Replay10,
    Forward10,
    SkipPrevious,
    SkipNext,
    Episodes,
    Bookmarks,
    GraphicEq,
    SubtitlesOff,
    VolumeLow,
    ChevronUp,
    ChevronDown,
    MonitorHeart,
    Storage,
    FastForward,
    FastRewind,
}

impl Icon {
    fn body(self) -> &'static str {
        match self {
            Self::Play => r#"<path d="M8 5v14l11-7z" fill="currentColor" stroke="none"/>"#,
            Self::Pause => r#"<rect x="6" y="5" width="4" height="14" rx="1.2" fill="currentColor" stroke="none"/><rect x="14" y="5" width="4" height="14" rx="1.2" fill="currentColor" stroke="none"/>"#,
            Self::Stop => r#"<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" stroke="none"/>"#,
            Self::Home => r#"<path d="M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>"#,
            Self::Library => r#"<rect x="3" y="4" width="7" height="7" rx="1.5"/><rect x="14" y="4" width="7" height="7" rx="1.5"/><rect x="3" y="13" width="7" height="7" rx="1.5"/><rect x="14" y="13" width="7" height="7" rx="1.5"/>"#,
            Self::Heart => r#"<path d="M12 21s-7-4.5-9-9a5 5 0 0 1 9-5 5 5 0 0 1 9 5c-2 4.5-9 9-9 9z"/>"#,
            Self::HeartFilled => r#"<path d="M12 21s-7-4.5-9-9a5 5 0 0 1 9-5 5 5 0 0 1 9 5c-2 4.5-9 9-9 9z" fill="currentColor"/>"#,
            Self::People => r#"<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c0-3.5 3-6 6.5-6s6.5 2.5 6.5 6"/><circle cx="17" cy="9" r="2.5"/><path d="M17 14c2.8 0 4.5 1.9 4.5 5"/>"#,
            Self::Folder => r#"<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h5l2 2h8A1.5 1.5 0 0 1 21 8.5v9A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5z"/>"#,
            Self::Settings => r#"<circle cx="12" cy="12" r="3.2"/><path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1 7 17M17 7l2.1-2.1"/>"#,
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#,
            Self::Back => r#"<path d="m15 6-6 6 6 6"/>"#,
            Self::ChevronLeft => r#"<path d="m14.5 6.5-5.5 5.5 5.5 5.5"/>"#,
            Self::ChevronRight => r#"<path d="m9.5 6.5 5.5 5.5-5.5 5.5"/>"#,
            Self::Check => r#"<path d="m5 12 4.5 4.5L19 7"/>"#,
            Self::Close => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
            Self::Minimize => r#"<path d="M6 12h12"/>"#,
            Self::Maximize => r#"<rect x="6" y="6" width="12" height="12" rx="1.8"/>"#,
            Self::Keyboard => r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h2M10 10h2M14 10h2M7 14h10"/>"#,
            Self::Refresh => r#"<path d="M20 12a8 8 0 1 1-2.3-5.7L20 8.5"/><path d="M20 4v4.5h-4.5"/>"#,
            Self::More => r#"<circle cx="5" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.5" fill="currentColor" stroke="none"/>"#,
            Self::Volume => r#"<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12"/>"#,
            Self::Mute => r#"<path d="M4 9v6h4l5 4V5L8 9z"/><path d="m17 9 5 6M22 9l-5 6"/>"#,
            Self::Fullscreen => r#"<path d="M4 9V5a1 1 0 0 1 1-1h4M20 9V5a1 1 0 0 0-1-1h-4M4 15v4a1 1 0 0 0 1 1h4M20 15v4a1 1 0 0 1-1 1h-4"/>"#,
            Self::ExitFullscreen => r#"<path d="M9 4v4a1 1 0 0 1-1 1H4M15 4v4a1 1 0 0 0 1 1h4M9 20v-4a1 1 0 0 0-1-1H4M15 20v-4a1 1 0 0 1 1-1h4"/>"#,
            Self::Diagnostics => r#"<path d="M3 12h4l2.5-6 4 12 2.5-6H21"/>"#,
            Self::Audio => r#"<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>"#,
            Self::Subtitles => r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 12h4M13 12h4M7 15.5h7"/>"#,
            Self::Speed => r#"<path d="M12 13l4-4"/><path d="M5.5 18a8 8 0 1 1 13 0"/>"#,
            Self::History => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>"#,
            Self::Trash => r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>"#,
            Self::Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
            Self::Filter => r#"<path d="M4 5h16l-6.5 7.5v6l-3-1.5v-4.5z"/>"#,
            Self::Sort => r#"<path d="M4 7h12M4 12h9M4 17h6M18 6v12m0 0-3-3m3 3 3-3"/>"#,
            Self::SelectAll => r#"<rect x="4" y="4" width="16" height="16" rx="3"/><path d="m8.5 12 2.5 2.5 4.5-5"/>"#,
            Self::QrCode => r#"<rect x="4" y="4" width="6" height="6" rx="1"/><rect x="14" y="4" width="6" height="6" rx="1"/><rect x="4" y="14" width="6" height="6" rx="1"/><path d="M14 14h2v2h-2zM18 14h2v6h-4v-2M14 18h2v2h-2z"/>"#,
            Self::Info => r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>"#,
            Self::Alert => r#"<path d="M12 4 3 19h18z"/><path d="M12 10v4M12 17h.01"/>"#,
            Self::Palette => r#"<path d="M12 3a9 9 0 1 0 0 18h1.1a1.9 1.9 0 0 0 1.9-1.9c0-.5-.2-.9-.5-1.2a1.8 1.8 0 0 1 1.3-3h1.2A4 4 0 0 0 21 11c0-4.4-4-8-9-8z"/><circle cx="7.5" cy="11.2" r="1.1" fill="currentColor" stroke="none"/><circle cx="10.2" cy="7.8" r="1.1" fill="currentColor" stroke="none"/><circle cx="14.4" cy="7.8" r="1.1" fill="currentColor" stroke="none"/><circle cx="17" cy="11.2" r="1.1" fill="currentColor" stroke="none"/>"#,
            Self::Account => r#"<circle cx="12" cy="8.2" r="3.6"/><path d="M4.8 19.8a7.2 7.2 0 0 1 14.4 0"/>"#,
            Self::ArrowBack => r#"<path d="M20 12H4.5"/><path d="m11 5-7 7 7 7"/>"#,
            // Clockwise / counter-clockwise ring with a left- (replay) or right- (forward) pointing head and "10".
            Self::Replay10 => r#"<path d="M12 5a7 7 0 1 0 7 7"/><path d="M12 11V5M12 1 7 6l5 5"/><path d="M9.2 11.6l1.2-.7v4.6"/><ellipse cx="13.9" cy="13.3" rx="1.8" ry="2.4"/>"#,
            Self::Forward10 => r#"<path d="M12 5a7 7 0 1 1-7 7"/><path d="M12 11V5M12 1l5 5-5 5"/><path d="M9.2 11.6l1.2-.7v4.6"/><ellipse cx="13.9" cy="13.3" rx="1.8" ry="2.4"/>"#,
            Self::SkipPrevious => r#"<path d="M7 5v14"/><path d="M18 6v12l-9-6z"/>"#,
            Self::SkipNext => r#"<path d="M17 5v14"/><path d="M6 6v12l9-6z"/>"#,
            Self::Episodes => r#"<path d="M7 4h12a2 2 0 0 1 2 2v11"/><rect x="3" y="7" width="18" height="13" rx="2"/><path d="m10 11 5 2.5-5 2.5z"/>"#,
            Self::Bookmarks => r#"<path d="M7 3h9a2 2 0 0 1 2 2v13"/><path d="M6 7h11v14l-5.5-3L6 21z"/>"#,
            Self::GraphicEq => r#"<path d="M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4"/>"#,
            Self::SubtitlesOff => r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 12h3M13 12h4M7 15.5h6"/><path d="M4 4l16 16"/>"#,
            Self::VolumeLow => r#"<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16.5 8.5a5 5 0 0 1 0 7"/>"#,
            Self::ChevronUp => r#"<path d="m7 14.5 5-5 5 5"/>"#,
            Self::ChevronDown => r#"<path d="m7 9.5 5 5 5-5"/>"#,
            Self::MonitorHeart => r#"<rect x="3" y="4" width="18" height="12" rx="1.8"/><path d="M12 16v3M8 20h8"/><path d="M6.5 10h2.5l1.5-3 2.5 6 1.5-3h2.5"/>"#,
            Self::Storage => r#"<ellipse cx="12" cy="6" rx="8" ry="3"/><path d="M4 6v6c0 1.66 3.58 3 8 3s8-1.34 8-3V6"/><path d="M4 12v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6"/>"#,
            Self::FastForward => r#"<path d="M13 6v12l8.5-6zM4 6v12l8.5-6z"/>"#,
            Self::FastRewind => r#"<path d="M11 18V6l-8.5 6zM20.5 6v12l-8.5-6z"/>"#,
        }
    }

    pub fn svg_bytes(self) -> Vec<u8> {
        // Explicit white stroke so `iced::widget::svg::Style { color }` cleanly recolors any tint.
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
            self.body().replace("currentColor", "#FFFFFF")
        )
        .into_bytes()
    }
}

pub const BRAND_LOGO_SVG: &[u8] = include_bytes!("../../../assets/icons/peek-logo.svg");

/// Renders the multi-stop PEeK brand logo without single-color tinting.
pub fn brand_logo<'a>(size: f32) -> iced::widget::Svg<'a> {
    let handle = Handle::from_memory(BRAND_LOGO_SVG);
    iced::widget::svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
}

/// Renders a crisp tinted SVG icon inside `size × size` logical pixels.
pub fn icon<'a>(kind: Icon, size: f32, color: Color) -> iced::widget::Svg<'a> {
    let handle = Handle::from_memory(kind.svg_bytes());
    iced::widget::svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        // SVG tinting uses RGB only in iced_wgpu. Carry alpha through the draw primitive.
        .opacity(color.a)
        .style(move |_theme, _status| svg::Style { color: Some(Color { a: 1.0, ..color }) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::{Headless, Renderer as _};
    use iced::advanced::widget::Tree;
    use iced::{Element, Point, Rectangle, Size};

    fn render_check(alpha: f32) -> Vec<u8> {
        let mut renderer = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(iced::Renderer::new(iced::Font::DEFAULT, 16.0.into(), Some("tiny-skia")))
            .expect("tiny-skia renderer");
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(24.0, 24.0));
        renderer.reset(viewport);
        let mut element: Element<'_, crate::messages::Message> =
            icon(Icon::Check, 24.0, Color { a: alpha, ..Color::WHITE }).into();
        let mut tree = Tree::new(element.as_widget());
        let node = element.as_widget_mut().layout(
            &mut tree, &renderer, &Limits::new(Size::ZERO, viewport.size()),
        );
        element.as_widget().draw(
            &tree, &mut renderer, &iced::Theme::Light,
            &iced::advanced::renderer::Style::default(),
            iced::advanced::Layout::new(&node), iced::mouse::Cursor::Unavailable, &viewport,
        );
        renderer.screenshot(Size::new(24, 24), 1.0, Color::TRANSPARENT)
    }

    #[test]
    fn icon_opacity_zero_has_no_pixels_and_half_alpha_is_linear() {
        let hidden = render_check(0.0);
        let half = render_check(0.5);
        let shown = render_check(1.0);
        assert_eq!(hidden.len(), 24 * 24 * 4);
        assert!(hidden.iter().all(|byte| *byte == 0), "fully transparent icon left visible RGBA bytes");

        let alpha_sum = |pixels: &[u8]| pixels.chunks_exact(4).map(|rgba| rgba[3] as u32).sum::<u32>();
        let half_alpha = alpha_sum(&half);
        let shown_alpha = alpha_sum(&shown);
        assert!(half_alpha > 0 && half_alpha < shown_alpha, "expected monotonic alpha, half={half_alpha}, shown={shown_alpha}");
        let ratio = half_alpha as f32 / shown_alpha as f32;
        assert!((ratio - 0.5).abs() < 0.015, "icon opacity was applied more than once, alpha ratio={ratio}");
        assert!(half.chunks_exact(4).zip(shown.chunks_exact(4)).all(|(half, shown)| half[3] <= shown[3]), "a half-opacity pixel exceeded the opaque icon");
    }

    #[test]
    fn all_icons_produce_valid_svg_markup() {
        let icons = [
            Icon::Play, Icon::Pause, Icon::Stop, Icon::Home, Icon::Library,
            Icon::Heart, Icon::HeartFilled, Icon::People, Icon::Folder,
            Icon::Settings, Icon::Search, Icon::Back, Icon::ChevronLeft,
            Icon::ChevronRight, Icon::Check, Icon::Close, Icon::Minimize,
            Icon::Maximize, Icon::Keyboard, Icon::Refresh, Icon::More,
            Icon::Volume, Icon::Mute, Icon::Fullscreen, Icon::ExitFullscreen,
            Icon::Diagnostics, Icon::Audio, Icon::Subtitles, Icon::Speed,
            Icon::History, Icon::Trash, Icon::Plus, Icon::Filter, Icon::Sort,
            Icon::SelectAll, Icon::QrCode, Icon::Info, Icon::Alert,
            Icon::Palette, Icon::Account,
            Icon::ArrowBack, Icon::Replay10, Icon::Forward10, Icon::SkipPrevious,
            Icon::SkipNext, Icon::Episodes, Icon::Bookmarks, Icon::GraphicEq,
            Icon::SubtitlesOff, Icon::VolumeLow, Icon::ChevronUp, Icon::ChevronDown,
            Icon::MonitorHeart, Icon::Storage, Icon::FastForward, Icon::FastRewind,
        ];
        for ic in icons {
            let s = String::from_utf8(ic.svg_bytes()).unwrap();
            assert!(s.starts_with("<svg ") && s.ends_with("</svg>"));
            assert!(!s.contains("currentColor"), "svg must be white-baked for color tinting");
        }
    }

    #[test]
    fn brand_logo_svg_is_valid_markup() {
        let s = std::str::from_utf8(BRAND_LOGO_SVG).expect("utf-8 brand logo svg");
        let trimmed = s.trim();
        assert!(trimmed.starts_with("<svg ") && trimmed.ends_with("</svg>"));
        assert!(trimmed.contains("viewBox=\"0 0 512 512\""));
    }
}
