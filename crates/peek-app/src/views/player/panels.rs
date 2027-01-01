//! Phase-one stand-ins for the original's player sheets (`playback_sheets.dart`, `PlaybackQualitySheet`,
//! `PlaybackDiagnosticsPanel`): smoked panels floated over the video with the original's row anatomy
//! (`28px` check column · title · `11px` tertiary detail) so the phase-three glass sheets only need
//! to swap the frame and motion. Everything here fades with the HUD progress `t`.

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::icons::{icon, Icon};
use crate::messages::{Message, PlayerPopover};
use crate::theme::{smoked_panel_style, PeekPalette, FONT_MONO, RADIUS_CARD, RADIUS_MENU};
use crate::views::ViewState;

use super::buttons::{
    format_player_time, rate_label, RATES, SPOTLIGHT, TEXT_SECONDARY, TEXT_TERTIARY, WHITE,
};
use super::hud::fade;
use super::island::current_chapter_index;

/// `PlaybackTrackSheet` detail string: `LANG · CODEC · channels · 默认 · 强制 · 外挂`.
pub fn track_detail(track: &peek_mpv::TrackInfo) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !track.lang.is_empty() {
        parts.push(track.lang.to_uppercase());
    }
    if !track.codec.is_empty() {
        parts.push(track.codec.to_uppercase());
    }
    if track.audio_channels > 0 {
        parts.push(channel_label(track.audio_channels));
    }
    if track.default {
        parts.push("默认".into());
    }
    if track.forced {
        parts.push("强制".into());
    }
    if track.external {
        parts.push("外挂".into());
    }
    parts.join(" · ")
}

fn channel_label(ch: u32) -> String {
    match ch {
        1 => "1.0".into(),
        2 => "2.0".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        other => format!("{other}ch"),
    }
}

/// Human title for a track (`page.dart:2219-2229`): `DisplayTitle`, else `语言 (编码)`, else `轨道 N`.
pub fn track_title(track: &peek_mpv::TrackInfo, kind_label: &str) -> String {
    if !track.title.is_empty() {
        return track.title.clone();
    }
    if !track.lang.is_empty() {
        return format!("{} ({})", track.lang, track.codec);
    }
    format!("{} #{}", kind_label, track.id)
}

fn row_button<'a>(
    selected: bool,
    on_press: Message,
    t: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let fill = Color::from_rgba(1.0, 1.0, 1.0, if selected { 0.28 * t } else { 0.0 });
    let hover = Color::from_rgba(1.0, 1.0, 1.0, if selected { 0.34 * t } else { 0.10 * t });
    button(container(content).width(Length::Fill).padding(Padding {
        top: 9.0,
        right: 12.0,
        bottom: 9.0,
        left: 10.0,
    }))
    .on_press(on_press)
    .padding(0)
    .style(move |_, status| button::Style {
        background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
            hover
        } else {
            fill
        })),
        border: Border {
            radius: RADIUS_MENU.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// `SizedBox(w28)[check 20 spotlight] + 8` leading column.
fn check_column(selected: bool, t: f32) -> Element<'static, Message> {
    let mark: Element<'static, Message> = if selected {
        icon(Icon::Check, 20.0, fade(SPOTLIGHT, t)).into()
    } else {
        Space::new().width(20.0).height(20.0).into()
    };
    container(mark)
        .width(Length::Fixed(28.0))
        .align_x(Alignment::Center)
        .into()
}

fn sheet_row<'a>(
    leading: Element<'a, Message>,
    title: String,
    detail: Option<String>,
    selected: bool,
    on_press: Message,
    t: f32,
) -> Element<'a, Message> {
    let mut body = column![text(title)
        .size(12)
        .color(fade(if selected { WHITE } else { TEXT_SECONDARY }, t))]
    .spacing(3.0);
    if let Some(detail) = detail {
        if !detail.is_empty() {
            body = body.push(text(detail).size(11).color(fade(TEXT_TERTIARY, t)));
        }
    }
    let inner = row![leading, Space::new().width(8.0), body]
        .align_y(Alignment::Center)
        .width(Length::Fill);
    row_button(selected, on_press, t, inner)
}

pub fn build_player_popover<'a>(s: &ViewState<'a>, t: f32) -> Option<Element<'a, Message>> {
    let p = PeekPalette::cinema();
    let body: Element<'a, Message> = match s.player_popover {
        PlayerPopover::None => return None,
        PlayerPopover::Speed => {
            let mut r = row![text("播放速度").size(12).color(fade(TEXT_TERTIARY, t))]
                .spacing(6.0)
                .align_y(Alignment::Center);
            for spd in RATES {
                r = r.push(rate_chip(spd, (s.player_speed - spd).abs() < 0.01, t));
            }
            r.into()
        }
        PlayerPopover::Audio => {
            let tracks: Vec<_> = s
                .player_tracks
                .iter()
                .filter(|tr| tr.kind == "audio")
                .collect();
            let mut c = column![text("选择音轨").size(12).color(fade(TEXT_TERTIARY, t))]
                .spacing(4.0)
                .width(Length::Fill);
            if tracks.is_empty() {
                c = c.push(text("当前媒体没有可切换的音轨。").size(12).color(fade(TEXT_TERTIARY, t)));
            }
            for tr in tracks {
                c = c.push(sheet_row(
                    check_column(tr.selected, t),
                    track_title(tr, "音轨"),
                    Some(track_detail(tr)),
                    tr.selected,
                    Message::PlayerSelectAudio(tr.id),
                    t,
                ));
            }
            c.into()
        }
        PlayerPopover::Subtitles => {
            let tracks: Vec<_> = s
                .player_tracks
                .iter()
                .filter(|tr| tr.kind == "sub")
                .collect();
            let any_sub = tracks.iter().any(|tr| tr.selected);
            let mut c = column![text("选择字幕").size(12).color(fade(TEXT_TERTIARY, t))]
                .spacing(4.0)
                .width(Length::Fill);
            c = c.push(sheet_row(
                check_column(!any_sub, t),
                "关闭字幕".into(),
                Some("不显示任何字幕".into()),
                !any_sub,
                Message::PlayerSelectSub(None),
                t,
            ));
            for tr in tracks {
                c = c.push(sheet_row(
                    check_column(tr.selected, t),
                    track_title(tr, "字幕"),
                    Some(track_detail(tr)),
                    tr.selected,
                    Message::PlayerSelectSub(Some(tr.id)),
                    t,
                ));
            }
            c.into()
        }
        PlayerPopover::Episodes => {
            let eps = s.player_episodes;
            let current = eps
                .iter()
                .position(|e| Some(e.id.as_str()) == s.active_item_id);
            let count = eps.len();
            let subtitle = match current {
                Some(i) => format!("{count} 集 · 当前第 {} 集", i + 1),
                None => format!("{count} 集"),
            };
            let mut c = column![
                text("选集").size(14).color(fade(WHITE, t)),
                text(subtitle).size(11).color(fade(TEXT_TERTIARY, t))
            ]
            .spacing(4.0)
            .width(Length::Fill);
            for (i, ep) in eps.iter().enumerate() {
                let is_current = Some(i) == current;
                let label = episode_label(ep);
                let status = if is_current {
                    "正在播放".to_string()
                } else if ep.played {
                    "已播放".into()
                } else if ep.resume_position_ms > 0 {
                    format!("上次看到 {}", format_player_time(ep.resume_position_ms))
                } else {
                    "未播放".into()
                };
                let marker: Element<'a, Message> = if is_current {
                    icon(Icon::Play, 18.0, fade(SPOTLIGHT, t)).into()
                } else {
                    text((i + 1).to_string())
                        .size(11)
                        .font(FONT_MONO)
                        .color(fade(TEXT_TERTIARY, t))
                        .into()
                };
                let leading: Element<'a, Message> = container(marker)
                    .width(Length::Fixed(30.0))
                    .align_x(Alignment::Center)
                    .into();
                c = c.push(sheet_row(
                    leading.into(),
                    label,
                    Some(status),
                    is_current,
                    Message::PlayerPlayEpisode(ep.clone()),
                    t,
                ));
            }
            c.into()
        }
        PlayerPopover::Chapters => {
            let chapters = s.player_chapters;
            let current = current_chapter_index(chapters, s.player_pos_ms);
            let mut c = column![
                text("章节导航").size(14).color(fade(WHITE, t)),
                text(format!("共 {} 个章节", chapters.len()))
                    .size(11)
                    .color(fade(TEXT_TERTIARY, t))
            ]
            .spacing(4.0)
            .width(Length::Fill);
            for (i, ch) in chapters.iter().enumerate() {
                let is_current = Some(i) == current;
                let leading = container(
                    text(format!("CH {:02}", i + 1))
                        .size(9)
                        .font(FONT_MONO)
                        .color(fade(if is_current { SPOTLIGHT } else { TEXT_TERTIARY }, t)),
                )
                .width(Length::Fixed(48.0));
                c = c.push(sheet_row(
                    leading.into(),
                    ch.name.clone(),
                    Some(format_player_time(ch.start_position_ms)),
                    is_current,
                    Message::PlayerSeekChapter(i),
                    t,
                ));
            }
            c.into()
        }
        PlayerPopover::Quality => {
            let current = s.settings.max_streaming_bitrate;
            let mut c = column![
                text("播放画质").size(14).color(fade(WHITE, t)),
                text(format!(
                    "当前上限 · {}",
                    current.label()
                ))
                .size(10)
                .font(FONT_MONO)
                .color(fade(TEXT_TERTIARY, t)),
                text("较低上限可能触发服务器转码；部分外部 STRM 流仍由源站决定实际画质。")
                    .size(11)
                    .color(fade(TEXT_TERTIARY, t)),
            ]
            .spacing(6.0)
            .width(Length::Fill);
            for b in peek_domain::PlaybackBitrate::ALL {
                let leading = container(text(b.compact_label())
                    .size(9)
                    .font(FONT_MONO)
                    .color(fade(if b == current { SPOTLIGHT } else { TEXT_TERTIARY }, t)))
                .width(Length::Fixed(34.0));
                c = c.push(sheet_row(
                    leading.into(),
                    b.label().to_string(),
                    Some(b.description()),
                    b == current,
                    Message::SetBitrate(b),
                    t,
                ));
            }
            c.into()
        }
    };

    let max_h = (s.window_size.height - 240.0).clamp(160.0, 420.0);
    let content: Element<'a, Message> = match s.player_popover {
        PlayerPopover::Speed => body,
        _ => scrollable(body).height(Length::Shrink).into(),
    };
    Some(
        container(content)
            .padding([12.0, 14.0])
            .max_width(560.0)
            .max_height(max_h)
            .style(move |_| smoked_panel_style(p, RADIUS_CARD))
            .into(),
    )
}

fn rate_chip(spd: f64, selected: bool, t: f32) -> Element<'static, Message> {
    let fill = if selected {
        Color { a: 0.22 * t, ..SPOTLIGHT }
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.06 * t)
    };
    let hover = Color::from_rgba(1.0, 1.0, 1.0, 0.14 * t);
    button(
        text(rate_label(spd))
            .size(12)
            .font(FONT_MONO)
            .color(fade(if selected { SPOTLIGHT } else { WHITE }, t)),
    )
    .on_press(Message::PlayerSetSpeed(spd))
    .padding([6.0, 12.0])
    .style(move |_, status| button::Style {
        background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
            hover
        } else {
            fill
        })),
        border: Border {
            radius: 99.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// Compact diagnostics card (full `PlaybackDiagnosticsPanel` arrives in phase three): parked
/// under the top bar at the right edge, mirroring the original's top-right overlay.
pub fn build_diag_card(s: &ViewState<'_>, t: f32) -> Element<'static, Message> {
    let p = PeekPalette::cinema();
    let snap = s.video_frame;
    let diag = if s.player_diag_text.is_empty() {
        format!(
            "transport={} | gpu={} | res={}x{} | seq={}",
            snap.mode.label(),
            s.backend.backend,
            snap.width,
            snap.height,
            snap.frame_seq
        )
    } else {
        format!(
            "transport={} | gpu={} | {}",
            snap.mode.label(),
            s.backend.backend,
            s.player_diag_text
        )
    };
    let status = match &snap.fallback_reason {
        Some(reason) => (Color::from_rgb8(0xD9, 0xB4, 0x82), format!("回退原因：{reason}")),
        None => (
            Color::from_rgb8(0x34, 0xD3, 0x99),
            "零拷贝通道正常 · 原始 URL 日志默认关闭".to_string(),
        ),
    };
    let col = column![
        text("PLAYBACK DIAGNOSTICS").size(9).font(FONT_MONO).color(fade(SPOTLIGHT, t)),
        text(diag).size(11).font(FONT_MONO).color(fade(WHITE, t)),
        text(status.1).size(10).color(fade(status.0, t)),
    ]
    .spacing(4.0)
    .padding([10.0, 14.0]);
    container(col)
        .max_width(640.0)
        .style(move |_| smoked_panel_style(p, RADIUS_CARD))
        .into()
}

/// `S01E02 · name` (`_episodeTitle`), or `特别篇 NN` for specials (season 0).
pub fn episode_label(ep: &peek_domain::MediaItem) -> String {
    match (ep.parent_index_number, ep.index_number) {
        (Some(0), Some(n)) => format!("特别篇 {n:02} · {}", ep.name),
        (Some(season), Some(episode)) => {
            format!("S{season:02}E{episode:02} · {}", ep.name)
        }
        _ => ep.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peek_mpv::TrackInfo;

    fn track(kind: &str, lang: &str, codec: &str, ch: u32, default: bool, external: bool) -> TrackInfo {
        TrackInfo {
            id: 1,
            kind: kind.into(),
            title: String::new(),
            lang: lang.into(),
            codec: codec.into(),
            selected: false,
            default,
            forced: false,
            external,
            audio_channels: ch,
        }
    }

    #[test]
    fn track_detail_joins_available_facts_with_middle_dots() {
        let t = track("audio", "chi", "aac", 6, true, false);
        assert_eq!(track_detail(&t), "CHI · AAC · 5.1 · 默认");
        let ext = track("sub", "eng", "srt", 0, false, true);
        assert_eq!(track_detail(&ext), "ENG · SRT · 外挂");
        let bare = track("audio", "", "", 0, false, false);
        assert_eq!(track_detail(&bare), "");
    }

    #[test]
    fn track_title_falls_back_to_language_then_index() {
        let mut t = track("audio", "jpn", "eac3", 6, false, false);
        assert_eq!(track_title(&t, "音轨"), "jpn (eac3)");
        t.title = "Japanese 5.1".into();
        assert_eq!(track_title(&t, "音轨"), "Japanese 5.1");
        t.title = String::new();
        t.lang = String::new();
        assert_eq!(track_title(&t, "音轨"), "音轨 #1");
    }
}
