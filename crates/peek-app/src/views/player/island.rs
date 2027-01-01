//! Bottom control island (`_PlaybackBottomBar` parity,
//! `f:\embyplayer\lib\src\features\player\presentation\playback_controls.dart:606-865`): a centred
//! crystal-refraction capsule (`radius 28`, max `960px`, bevel `14` / refract `13.5` /
//! dispersion `0.14`, `canvas@26%` tint) stacking the chapter rail, the 48px timeline (buffered
//! segment + chapter ticks + lens thumb) and the icon control row with the Spotlight Gold play
//! button. Breakpoints (`680 / 470 / 940`) follow the original exactly.

use iced::widget::shader::Shader;
use iced::widget::{button, container, row, stack, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};
use peek_domain::{MediaChapter, MediaItem};

use crate::icons::{icon, Icon};
use crate::messages::{Message, PlayerPopover};
use crate::theme::{smoked_panel_style, FONT_MONO, PeekPalette};
use crate::views::{truncate_title, ViewState};
use crate::widgets::backdrop::backdrop;
use crate::widgets::controls::RealGlassPillProgram;
use crate::widgets::liquid_slider::PeekLiquidSlider;

use super::buttons::{
    format_player_time, hud_icon_button, hud_icon_button_disabled, prominent_play_button,
    rate_pill, volume_icon, SPOTLIGHT, TEXT_SECONDARY, TEXT_TERTIARY, WHITE,
};
use super::hud::fade;

pub const ISLAND_MAX_W: f32 = 960.0;
/// `RealDockRefractPrimitive` uniform slot owned by the island (`DESIGN.md` slot map).
pub const ISLAND_SLOT: u8 = 5;
const COMPACT_W: f32 = 680.0;
const VERY_COMPACT_W: f32 = 470.0;
const QUEUE_TRANSPORT_W: f32 = 940.0;
const TIMELINE_H: f32 = 28.0;
const TRACK_INSET: f32 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandMetrics {
    /// `< 680px`: hide ±10s and the volume slider, tighten padding, radius `22`.
    pub compact: bool,
    /// `< 470px`: hide the rate pill, shorten the time label.
    pub very_compact: bool,
    /// Queue present and `>= 940px`: show previous / episodes / next; below that episodes only.
    pub queue_transport: bool,
    pub width: f32,
    pub radius: f32,
    pub outer_pad: f32,
    /// `[top, right, bottom, left]`
    pub inner: [f32; 4],
}

pub fn island_metrics(window_w: f32, queue_available: bool) -> IslandMetrics {
    let compact = window_w < COMPACT_W;
    let very_compact = window_w < VERY_COMPACT_W;
    let queue_transport = queue_available && window_w >= QUEUE_TRANSPORT_W;
    let outer_pad = if compact { 10.0 } else { 22.0 };
    let available = (window_w - outer_pad * 2.0).max(0.0);
    let width = if compact {
        available
    } else {
        available.min(ISLAND_MAX_W)
    };
    IslandMetrics {
        compact,
        very_compact,
        queue_transport,
        width,
        radius: if compact { 22.0 } else { 28.0 },
        outer_pad,
        inner: if compact {
            [4.0, 12.0, 6.0, 12.0]
        } else {
            [6.0, 18.0, 8.0, 18.0]
        },
    }
}

/// Index of the chapter containing `pos_ms` (last chapter whose start is `<= pos`).
pub fn current_chapter_index(chapters: &[MediaChapter], pos_ms: u64) -> Option<usize> {
    chapters
        .iter()
        .rposition(|c| c.start_position_ms <= pos_ms)
}

/// Chapter tick ratios for chapters strictly inside `(0, duration)` (`controls.dart:928-934`).
pub fn chapter_marks(chapters: &[MediaChapter], dur_ms: u64) -> Vec<f32> {
    if dur_ms == 0 {
        return Vec::new();
    }
    chapters
        .iter()
        .filter(|c| c.start_position_ms > 0 && c.start_position_ms < dur_ms)
        .map(|c| c.start_position_ms as f32 / dur_ms as f32)
        .collect()
}

pub fn build_island<'a>(s: &ViewState<'a>, t: f32) -> Element<'a, Message> {
    let p = PeekPalette::cinema();
    let m = island_metrics(s.window_size.width, !s.player_episodes.is_empty());
    let dur = s.player_dur_ms.max(1);
    let actual_value = s.player_pos_ms.min(dur) as f32 / dur as f32;
    let cur = s.player_seek_preview_ms.unwrap_or(s.player_pos_ms).min(dur);
    let value = cur as f32 / dur as f32;
    let buffered = ((s.player_buffered_ms.min(dur) as f32 / dur as f32).max(actual_value)).min(1.0);
    let marks = chapter_marks(s.player_chapters, dur);

    let mut col = iced::widget::Column::new();
    if !s.player_chapters.is_empty() {
        col = col.push(chapter_rail(s, t));
    }
    col = col.push(timeline(s, value, buffered, marks, m, dur, t));
    col = col.push(control_row(s, m, cur, t));
    let content = container(col).padding(Padding {
        top: m.inner[0],
        right: m.inner[1],
        bottom: m.inner[2],
        left: m.inner[3],
    });

    // `PeekRefractionPreset.crystal`: bevel 14 / refract 13.5 / dispersion 0.14 / tint canvas@26%.
    let glass = Shader::new(RealGlassPillProgram {
        slot: ISLAND_SLOT,
        radius: m.radius,
        bevel: 14.0,
        refract: 13.5,
        dispersion: 0.14,
        opacity: t,
        is_light: false,
        accent: [SPOTLIGHT.r, SPOTLIGHT.g, SPOTLIGHT.b, 0.45],
        base_tint: [p.canvas.r, p.canvas.g, p.canvas.b, 0.26],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    container(backdrop(glass, content))
        .width(Length::Fixed(m.width))
        .into()
}

fn chapter_rail<'a>(s: &ViewState<'a>, t: f32) -> Element<'a, Message> {
    let Some(idx) = current_chapter_index(s.player_chapters, s.player_pos_ms) else {
        return Space::new().height(0.0).into();
    };
    let name = truncate_title(&s.player_chapters[idx].name, 48);
    let content = row![
        icon(Icon::Bookmarks, 14.0, fade(SPOTLIGHT, t)),
        Space::new().width(7.0),
        text(format!("CH {:02}", idx + 1))
            .size(9)
            .font(FONT_MONO)
            .color(fade(SPOTLIGHT, t)),
        Space::new().width(8.0),
        text(name)
            .size(11)
            .color(fade(TEXT_SECONDARY, t))
            .wrapping(iced::widget::text::Wrapping::None),
        Space::new().width(4.0),
        icon(Icon::ChevronUp, 16.0, fade(TEXT_TERTIARY, t)),
    ]
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 4.0,
        right: 8.0,
        bottom: 0.0,
        left: 8.0,
    });
    button(content)
        .on_press(Message::PlayerTogglePopover(PlayerPopover::Chapters))
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
                Color::from_rgba(1.0, 1.0, 1.0, 0.08 * t)
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: 10.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn timeline<'a>(
    s: &ViewState<'a>,
    value: f32,
    buffered: f32,
    marks: Vec<f32>,
    m: IslandMetrics,
    dur: u64,
    t: f32,
) -> Element<'a, Message> {
    let durf = dur as f32;
    let slider = PeekLiquidSlider::new(value, move |v| Message::PlayerSeekPreview((v * durf) as u64))
        .secondary(Some(buffered))
        .marks(marks)
        .active_color(fade(SPOTLIGHT, t))
        .track_height(3.5)
        .inset(TRACK_INSET)
        .height(TIMELINE_H)
        .on_release(Message::PlayerSeekCommit)
        .on_hover(move |v| Message::PlayerSeekHover(v.map(|r| (r * durf) as u64)));

    // Hover bubble (peek-rs enhancement): timestamp + chapter under the pointer, also while scrubbing.
    let Some(ms) = s.player_hover_ms.or(s.player_seek_preview_ms) else {
        return slider.into();
    };
    let ratio = ms.min(dur) as f32 / durf;
    let chapter = current_chapter_index(s.player_chapters, ms)
        .and_then(|i| s.player_chapters.get(i))
        .map(|c| c.name.as_str());
    let (bubble, bubble_w) = hover_bubble(ms, chapter, t);
    let track_w = (m.width - m.inner[3] - m.inner[1] - TRACK_INSET * 2.0).max(10.0);
    let x = m.inner[3] + TRACK_INSET + track_w * ratio;
    let left = (x - bubble_w * 0.5).clamp(m.inner[3], (m.width - m.inner[1] - bubble_w).max(0.0));
    let positioned = container(bubble).padding(Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left,
    });
    stack![slider, positioned].into()
}

/// Rough advance width of `s` set in `size` px (Cascadia Mono ≈ 0.6em, CJK ≈ 1.0em, Latin ≈ 0.5em).
pub fn estimate_text_width(s: &str, size: f32) -> f32 {
    s.chars()
        .map(|c| {
            if c >= '\u{2E80}' {
                size
            } else if c.is_ascii_uppercase() || c.is_ascii_digit() {
                0.62 * size
            } else {
                0.52 * size
            }
        })
        .sum()
}

fn hover_bubble<'a>(ms: u64, chapter: Option<&'a str>, t: f32) -> (Element<'a, Message>, f32) {
    let time = format_player_time(ms);
    let mut content = row![text(time.clone())
        .size(11)
        .font(FONT_MONO)
        .color(fade(WHITE, t))]
    .spacing(6.0)
    .align_y(Alignment::Center);
    let mut width = 16.0 + estimate_text_width(&time, 11.0);
    if let Some(name) = chapter {
        let name = truncate_title(name, 18);
        width += 6.0 + estimate_text_width(&name, 11.0);
        content = content.push(
            text(name)
                .size(11)
                .color(fade(TEXT_SECONDARY, t))
                .wrapping(iced::widget::text::Wrapping::None),
        );
    }
    let bubble = container(content)
        .padding([4.0, 8.0])
        .style(move |_| smoked_panel_style(PeekPalette::cinema(), 8.0));
    (bubble.into(), width.ceil())
}

fn control_row<'a>(s: &ViewState<'a>, m: IslandMetrics, cur_ms: u64, t: f32) -> Element<'a, Message> {
    let dur = s.player_dur_ms.max(1);
    let mut r = row![].spacing(2.0).align_y(Alignment::Center);

    r = r.push(prominent_play_button(s.player_paused, t));

    if !m.compact {
        r = r
            .push(Space::new().width(2.0))
            .push(hud_icon_button(
                Icon::Replay10,
                "后退 10 秒",
                Some("←"),
                Message::PlayerSeekDelta(-10.0),
                t,
                false,
            ))
            .push(hud_icon_button(
                Icon::Forward10,
                "前进 10 秒",
                Some("→"),
                Message::PlayerSeekDelta(10.0),
                t,
                false,
            ));
    }

    let queue = !s.player_episodes.is_empty();
    if queue {
        let (prev, next) = find_adjacent_episodes(s.player_episodes, s.active_item_id);
        let episodes = || {
            hud_icon_button(
                Icon::Episodes,
                "选集",
                None,
                Message::PlayerTogglePopover(PlayerPopover::Episodes),
                t,
                s.player_popover == PlayerPopover::Episodes,
            )
        };
        if m.queue_transport {
            r = r
                .push(match prev {
                    Some(ep) => hud_icon_button(
                        Icon::SkipPrevious,
                        "上一集",
                        Some("P"),
                        Message::PlayerPlayEpisode(ep.clone()),
                        t,
                        false,
                    ),
                    None => hud_icon_button_disabled(Icon::SkipPrevious, "上一集", Some("P"), t),
                })
                .push(episodes())
                .push(match next {
                    Some(ep) => hud_icon_button(
                        Icon::SkipNext,
                        "下一集",
                        Some("N"),
                        Message::PlayerPlayEpisode(ep.clone()),
                        t,
                        false,
                    ),
                    None => hud_icon_button_disabled(Icon::SkipNext, "下一集", Some("N"), t),
                });
        } else {
            r = r.push(episodes());
        }
    }

    r = r.push(Space::new().width(4.0));
    let time_label = if m.very_compact {
        format_player_time(cur_ms)
    } else {
        format!(
            "{} / {}",
            format_player_time(cur_ms),
            format_player_time(dur)
        )
    };
    r = r.push(
        text(time_label)
            .size(if m.very_compact { 9.0 } else { 11.0 })
            .font(FONT_MONO)
            .color(fade(TEXT_SECONDARY, t)),
    );

    r = r.push(Space::new().width(Length::Fill));

    if !m.compact {
        let shown_volume = if s.player_muted { 0.0 } else { s.player_volume };
        r = r
            .push(hud_icon_button(
                volume_icon(shown_volume),
                if shown_volume <= 0.0 { "取消静音" } else { "静音" },
                Some("M"),
                Message::PlayerToggleMute,
                t,
                s.player_muted,
            ))
            .push(
                container(
                    PeekLiquidSlider::new((shown_volume / 100.0) as f32, |v| {
                        Message::PlayerSetVolume(v as f64 * 100.0)
                    })
                    .active_color(fade(TEXT_SECONDARY, t))
                    .track_height(3.0)
                    .inset(8.0)
                    .compact(true)
                    .height(26.0),
                )
                .width(Length::Fixed(92.0)),
            )
            .push(Space::new().width(4.0));
    }

    let audio_label = track_label(s, "audio").unwrap_or_else(|| "默认".to_string());
    r = r.push(hud_icon_button(
        Icon::GraphicEq,
        format!("音轨：{audio_label}"),
        None,
        Message::PlayerTogglePopover(PlayerPopover::Audio),
        t,
        s.player_popover == PlayerPopover::Audio,
    ));

    let sub_label = track_label(s, "sub");
    let subs_off = sub_label.as_deref() == Some("关闭") || sub_label.is_none();
    r = r.push(hud_icon_button(
        if subs_off { Icon::SubtitlesOff } else { Icon::Subtitles },
        format!("字幕：{}", sub_label.unwrap_or_else(|| "关闭".to_string())),
        None,
        Message::PlayerTogglePopover(PlayerPopover::Subtitles),
        t,
        s.player_popover == PlayerPopover::Subtitles,
    ));

    if !m.very_compact {
        r = r.push(rate_pill(
            s.player_speed,
            s.player_popover == PlayerPopover::Speed,
            t,
        ));
    }

    r = r.push(hud_icon_button(
        if s.player_fullscreen {
            Icon::ExitFullscreen
        } else {
            Icon::Fullscreen
        },
        if s.player_fullscreen {
            "退出全屏"
        } else {
            "全屏"
        },
        Some("F"),
        Message::PlayerToggleFullscreen,
        t,
        s.player_fullscreen,
    ));

    r.into()
}

/// Selected track title for a kind, falling back to `关闭` for subtitles with nothing selected.
fn track_label(s: &ViewState<'_>, kind: &str) -> Option<String> {
    let selected = s
        .player_tracks
        .iter()
        .find(|tr| tr.kind == kind && tr.selected)?;
    let label = if !selected.title.is_empty() {
        selected.title.clone()
    } else if !selected.lang.is_empty() {
        selected.lang.clone()
    } else {
        format!("轨道 #{}", selected.id)
    };
    Some(label)
}

pub fn find_adjacent_episodes<'a>(
    episodes: &'a [MediaItem],
    active_id: Option<&'a str>,
) -> (Option<&'a MediaItem>, Option<&'a MediaItem>) {
    let Some(id) = active_id else {
        return (None, None);
    };
    let Some(idx) = episodes.iter().position(|e| e.id == id) else {
        return (None, None);
    };
    (
        idx.checked_sub(1).and_then(|i| episodes.get(i)),
        episodes.get(idx + 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use peek_domain::MediaChapter;

    fn chapter(name: &str, sec: u64) -> MediaChapter {
        MediaChapter {
            name: name.into(),
            start_position_ms: sec * 1000,
        }
    }

    #[test]
    fn island_breakpoints_match_original() {
        // Default window: full island capped at 960.
        let wide = island_metrics(1280.0, true);
        assert!(!wide.compact && !wide.very_compact);
        assert!(wide.queue_transport);
        assert_eq!(wide.width, 960.0);
        assert_eq!(wide.radius, 28.0);

        // 940px is the inclusive queue-transport threshold on the *window* width.
        let at_threshold = island_metrics(940.0, true);
        assert!(at_threshold.queue_transport);
        assert_eq!(at_threshold.width, 896.0);
        let below = island_metrics(939.0, true);
        assert!(!below.queue_transport);

        // No queue → never transport even when wide.
        assert!(!island_metrics(1920.0, false).queue_transport);

        // Minimum app window keeps the full control set but shrinks the island.
        let min = island_metrics(720.0, true);
        assert!(!min.compact);
        assert_eq!(min.width, 676.0);

        // Compact: fills the width with 10px margins.
        let compact = island_metrics(600.0, true);
        assert!(compact.compact && !compact.very_compact);
        assert_eq!(compact.width, 580.0);
        assert_eq!(compact.radius, 22.0);

        let tiny = island_metrics(460.0, true);
        assert!(tiny.very_compact);
    }

    #[test]
    fn chapter_index_and_marks_follow_original_rules() {
        let chapters = vec![
            chapter("Intro", 0),
            chapter("Act I", 180),
            chapter("Act II", 970),
            chapter("Credits", 3600),
        ];
        let dur = 3_600_000;
        assert_eq!(current_chapter_index(&chapters, 0), Some(0));
        assert_eq!(current_chapter_index(&chapters, 179_999), Some(0));
        assert_eq!(current_chapter_index(&chapters, 180_000), Some(1));
        assert_eq!(current_chapter_index(&chapters, 5_000_000), Some(3));
        assert_eq!(current_chapter_index(&[], 10), None);

        // Only chapters strictly inside (0, duration) become ticks.
        let marks = chapter_marks(&chapters, dur);
        assert_eq!(marks.len(), 2);
        assert!((marks[0] - 0.05).abs() < 1e-6);
        assert!((marks[1] - 970.0 / 3600.0).abs() < 1e-6);
        assert!(chapter_marks(&chapters, 0).is_empty());
    }
}
