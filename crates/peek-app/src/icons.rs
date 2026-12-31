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

/// Renders a crisp tinted SVG icon inside `size × size` logical pixels.
pub fn icon<'a>(kind: Icon, size: f32, color: Color) -> iced::widget::Svg<'a> {
    let handle = Handle::from_memory(kind.svg_bytes());
    iced::widget::svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        ];
        for ic in icons {
            let s = String::from_utf8(ic.svg_bytes()).unwrap();
            assert!(s.starts_with("<svg ") && s.ends_with("</svg>"));
            assert!(!s.contains("currentColor"), "svg must be white-baked for color tinting");
        }
    }
}
