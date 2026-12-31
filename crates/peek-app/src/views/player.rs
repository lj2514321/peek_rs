//! Immersive in-app player (`Page::Player`) rendered directly inside `iced_wgpu`'s
//! `scene_tex` so Liquid Glass HUD controls refract live video frames.
//! Always uses calm cinema-dark HUD chrome regardless of light/dark browsing theme.

use iced::gradient::Linear;
use iced::widget::shader::{self, Shader};
use iced::widget::{button, column, container, mouse_area, row, slider, stack, text, Space};
use iced::{Alignment, Background, Color, Element, Length, Padding, Radians, Rectangle};
use peek_domain::{AppThemePreset, MediaItem};
use peek_gpu::VideoSurfacePrimitive;
use peek_mpv::{TrackInfo, TransportMode};

use crate::icons::{icon, Icon};
use crate::messages::{Message, PlayerPopover};
use crate::theme::{
    badge_style, cinema_slider_style, dock_item_style, pill_button_style, primary_cta_style,
    smoked_panel_style, PeekPalette, FONT_MONO, RADIUS_BADGE, RADIUS_BUTTON, RADIUS_CAPSULE,
    RADIUS_CARD, RADIUS_STAGE,
};
use crate::views::shell::win_btn;
use crate::views::{format_ms, truncate_title, ViewState};
use crate::widgets::controls::{glass_capsule_alpha, RealGlassPillProgram};

pub fn build_immersive_player_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    // Player room stays dark-neutral cinema regardless of M3 light browsing mode.
    let p = PeekPalette::for_preset(AppThemePreset::ChampagneCinema);
    let snap = s.video_frame;
    let hud_a = s.player_hud_opacity.clamp(0.0, 1.0);
    let hud_visible = hud_a > 0.03;

    let video_layer = Shader::new(VideoProgram {
        is_sw_mode: snap.mode == TransportMode::SoftwareUpload,
        width: snap.width,
        height: snap.height,
        generation: snap.generation,
        frame_seq: snap.frame_seq,
        nt_handles: snap.nt_handles,
        front_idx: snap.front_idx,
        sw_rgba: snap.sw_rgba.clone(),
        letterbox_rgb: [0.024, 0.028, 0.039],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let video_hit = mouse_area(video_layer)
        .on_press(Message::PlayerVideoClicked)
        .on_move(|_| Message::PlayerWakeHud);

    let mut layers = stack![video_hit];

    if let Some(err) = s.player_error {
        let mode_label = snap.mode.label();
        let err_card = container(
            column![
                icon(Icon::Alert, 28.0, p.danger),
                text("播放启动失败").size(20).color(p.text_primary),
                text(err).size(13).color(p.danger),
                text(format!(
                    "当前帧传输模式：{}  |  后端：{}",
                    mode_label,
                    s.backend.backend.to_ascii_uppercase()
                ))
                .size(11)
                .font(FONT_MONO)
                .color(p.text_muted),
                Space::new().height(6),
                row![
                    button(text("重试播放").size(13))
                        .on_press(Message::PlayerRetry)
                        .style(primary_cta_style(p, RADIUS_CAPSULE))
                        .padding([9, 22]),
                    button(text("返回上一页").size(13))
                        .on_press(Message::PlayerStop)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([9, 20]),
                ]
                .spacing(12),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .padding(28),
        )
        .max_width(480.0)
        .style(move |_| smoked_panel_style(p, RADIUS_STAGE));

        layers = layers.push(
            container(err_card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        );
    }

    if hud_visible {
        let top_scrim = container(Space::new().width(Length::Fill).height(Length::Fixed(104.0)))
            .width(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Gradient(
                    Linear::new(Radians(std::f32::consts::PI))
                        .add_stop(0.0, Color::from_rgba(0.02, 0.03, 0.05, 0.72 * hud_a))
                        .add_stop(1.0, Color::TRANSPARENT)
                        .into(),
                )),
                ..Default::default()
            });
        let bottom_scrim = container(Space::new().width(Length::Fill).height(Length::Fixed(164.0)))
            .width(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Gradient(
                    Linear::new(Radians(std::f32::consts::PI))
                        .add_stop(0.0, Color::TRANSPARENT)
                        .add_stop(1.0, Color::from_rgba(0.02, 0.03, 0.05, 0.78 * hud_a))
                        .into(),
                )),
                ..Default::default()
            });

        let title_str = truncate_title(s.active_title.unwrap_or("播放器"), 44);
        let mode_badge = if snap.mode == TransportMode::GpuInteropD3d11 {
            format!("{} · {}", snap.mode.label(), s.backend.backend)
        } else {
            format!("{} (回退)", snap.mode.label())
        };
        let mode_color = if snap.mode == TransportMode::GpuInteropD3d11 {
            p.success
        } else {
            p.warning
        };

        let back_pill = glass_capsule_alpha(
            1,
            button(
                row![icon(Icon::Back, 14.0, p.text_primary), text("返回").size(12)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::PlayerStop)
            .padding([8, 12])
            .style(dock_item_style(p, false))
            .into(),
            Length::Fixed(86.0),
            38.0,
            p,
            0.28,
            hud_a,
        );

        let title_w = (title_str.chars().count() as f32 * 10.5
            + mode_badge.chars().count() as f32 * 6.5
            + 68.0)
            .clamp(220.0, 520.0);
        let title_pill = glass_capsule_alpha(
            2,
            row![
                text(title_str).size(13).color(Color { a: hud_a, ..p.text_primary }),
                Space::new().width(10),
                container(text(mode_badge).size(10).font(FONT_MONO).color(Color { a: hud_a, ..mode_color }))
                    .padding([2, 8])
                    .style(move |_| badge_style(
                        Color::from_rgba(0.03, 0.04, 0.07, 0.58 * hud_a),
                        Color::from_rgba(1.0, 1.0, 1.0, 0.18 * hud_a),
                        RADIUS_BADGE,
                    )),
            ]
            .align_y(Alignment::Center)
            .padding([0, 16])
            .into(),
            Length::Fixed(title_w),
            38.0,
            p,
            0.28,
            hud_a,
        );

        let diag_fs_pill = glass_capsule_alpha(
            3,
            row![
                button(
                    row![icon(Icon::Diagnostics, 13.0, if s.player_show_diag { p.accent_light } else { p.text_secondary }), text("诊断").size(12)]
                        .spacing(5)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerToggleDiagnostics)
                .padding([7, 10])
                .style(dock_item_style(p, s.player_show_diag)),
                button(
                    row![
                        icon(
                            if s.player_fullscreen { Icon::ExitFullscreen } else { Icon::Fullscreen },
                            13.0,
                            if s.player_fullscreen { p.accent_light } else { p.text_secondary },
                        ),
                        text(if s.player_fullscreen { "退出全屏" } else { "全屏" }).size(12),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerToggleFullscreen)
                .padding([7, 10])
                .style(dock_item_style(p, s.player_fullscreen)),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .padding([0, 6])
            .into(),
            Length::Fixed(if s.player_fullscreen { 168.0 } else { 146.0 }),
            38.0,
            p,
            0.28,
            hud_a,
        );

        let drag_gap = button(Space::new().width(Length::Fill).height(Length::Fixed(38.0)))
            .on_press(Message::WindowDrag)
            .width(Length::Fill)
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            });

        let mut top_row = row![back_pill, title_pill, drag_gap, diag_fs_pill]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding([12, 18]);
        if !s.player_fullscreen {
            let win_controls = glass_capsule_alpha(
                4,
                row![
                    win_btn(Icon::Minimize, Message::WindowMinimize, p, false),
                    win_btn(Icon::Maximize, Message::WindowToggleMaximize, p, false),
                    win_btn(Icon::Close, Message::WindowClose, p, true),
                ]
                .spacing(2)
                .align_y(Alignment::Center)
                .padding([0, 4])
                .into(),
                Length::Fixed(104.0),
                38.0,
                p,
                0.28,
                hud_a,
            );
            top_row = top_row.push(win_controls);
        }

        let dur_ms = s.player_dur_ms.max(1);
        let cur_ms = s.player_seek_preview_ms.unwrap_or(s.player_pos_ms).min(dur_ms);
        let seek_slider = slider(0.0..=(dur_ms as f64), cur_ms as f64, |v| {
            Message::PlayerSeekPreview(v as u64)
        })
        .on_release(Message::PlayerSeekCommit)
        .step(500.0)
        .style(cinema_slider_style(p));

        let (prev_ep, next_ep) = find_adjacent_episodes(s.player_episodes, s.active_item_id);
        let audio_count = s.player_tracks.iter().filter(|t| t.kind == "audio").count();
        let sub_count = s.player_tracks.iter().filter(|t| t.kind == "sub").count();

        let mut controls = row![].spacing(8).align_y(Alignment::Center);
        if let Some(ep) = prev_ep {
            controls = controls.push(
                button(text("‹ 上集").size(11))
                    .on_press(Message::PlayerPlayEpisode(ep.clone()))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 10]),
            );
        }
        controls = controls
            .push(
                button(text("-10s").size(11).font(FONT_MONO))
                    .on_press(Message::PlayerSeekDelta(-10.0))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 10]),
            )
            .push(
                button(
                    row![
                        icon(if s.player_paused { Icon::Play } else { Icon::Pause }, 14.0, p.on_accent),
                        text(if s.player_paused { "播放" } else { "暂停" }).size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerTogglePause)
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([7, 18]),
            )
            .push(
                button(text("+10s").size(11).font(FONT_MONO))
                    .on_press(Message::PlayerSeekDelta(10.0))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 10]),
            );
        if let Some(ep) = next_ep {
            controls = controls.push(
                button(text("下集 ›").size(11))
                    .on_press(Message::PlayerPlayEpisode(ep.clone()))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 10]),
            );
        }

        let muted = s.player_muted || s.player_volume <= 0.5;
        controls = controls
            .push(Space::new().width(Length::Fill))
            .push(
                button(
                    row![
                        icon(if muted { Icon::Mute } else { Icon::Volume }, 13.0, if muted { p.danger } else { p.text_secondary }),
                        text(format!("{:.0}", if muted { 0.0 } else { s.player_volume })).size(11).font(FONT_MONO),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerToggleMute)
                .style(pill_button_style(p, s.player_muted, RADIUS_CAPSULE))
                .padding([5, 10]),
            )
            .push(
                container(
                    slider(0.0..=100.0, if s.player_muted { 0.0 } else { s.player_volume }, Message::PlayerSetVolume)
                        .step(1.0)
                        .style(cinema_slider_style(p)),
                )
                .width(Length::Fixed(86.0)),
            )
            .push(
                button(
                    row![icon(Icon::Speed, 13.0, p.text_secondary), text(format!("{:.2}x", s.player_speed)).size(11).font(FONT_MONO)]
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerTogglePopover(PlayerPopover::Speed))
                .style(pill_button_style(p, s.player_popover == PlayerPopover::Speed, RADIUS_CAPSULE))
                .padding([5, 10]),
            );
        if audio_count > 0 {
            controls = controls.push(
                button(
                    row![icon(Icon::Audio, 13.0, p.text_secondary), text(format!("{audio_count}")).size(11).font(FONT_MONO)]
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerTogglePopover(PlayerPopover::Audio))
                .style(pill_button_style(p, s.player_popover == PlayerPopover::Audio, RADIUS_CAPSULE))
                .padding([5, 10]),
            );
        }
        if sub_count > 0 {
            controls = controls.push(
                button(
                    row![icon(Icon::Subtitles, 13.0, p.text_secondary), text(format!("{sub_count}")).size(11).font(FONT_MONO)]
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::PlayerTogglePopover(PlayerPopover::Subtitles))
                .style(pill_button_style(p, s.player_popover == PlayerPopover::Subtitles, RADIUS_CAPSULE))
                .padding([5, 10]),
            );
        }
        controls = controls.push(
            button(
                row![icon(Icon::Stop, 11.0, p.text_secondary), text("停止").size(11)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::PlayerStop)
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([5, 12]),
        );

        let bar_inner = column![
            row![
                text(format_ms(cur_ms)).size(11).font(FONT_MONO).color(Color::WHITE),
                Space::new().width(10),
                container(seek_slider).width(Length::Fill),
                Space::new().width(10),
                text(format_ms(s.player_dur_ms)).size(11).font(FONT_MONO).color(Color::from_rgba(1.0, 1.0, 1.0, 0.78)),
            ]
            .align_y(Alignment::Center),
            controls,
        ]
        .spacing(8)
        .padding([12, 20]);

        let control_glass_bg = Shader::new(RealGlassPillProgram {
            slot: 5,
            radius: 22.0,
            bevel: 12.0,
            refract: 12.0,
            dispersion: 0.13,
            opacity: hud_a,
            is_light: false,
            accent: [p.accent.r, p.accent.g, p.accent.b, 0.45],
            base_tint: [0.07, 0.08, 0.11, 0.34],
        })
        .width(Length::Fill)
        .height(Length::Fill);

        let control_bar = container(stack![control_glass_bg, bar_inner])
            .max_width(980.0)
            .width(Length::Fill)
            .height(Length::Fixed(88.0));

        let mut bottom_stack = column![].spacing(10).align_x(Alignment::End);
        if s.player_show_diag {
            let diag_str = if s.player_diag_text.is_empty() {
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
            bottom_stack = bottom_stack.push(
                container(
                    column![
                        text("播放器诊断").size(12).color(p.accent_light),
                        text(diag_str).size(11).font(FONT_MONO).color(p.projector_sky),
                        if let Some(reason) = &snap.fallback_reason {
                            text(format!("回退原因：{reason}")).size(10).color(p.warning)
                        } else {
                            text("零拷贝通道正常 · 原始 URL 日志默认关闭").size(10).color(p.success)
                        },
                    ]
                    .spacing(4)
                    .padding([10, 14]),
                )
                .max_width(640.0)
                .style(move |_| smoked_panel_style(p, RADIUS_CARD)),
            );
        }

        if s.player_popover != PlayerPopover::None {
            bottom_stack = bottom_stack.push(build_player_popover(s, p));
        }

        bottom_stack = bottom_stack.push(control_bar);

        layers = layers
            .push(
                container(top_scrim)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Alignment::Start),
            )
            .push(
                container(bottom_scrim)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Alignment::End),
            )
            .push(
                container(top_row)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Alignment::Start),
            )
            .push(
                container(container(bottom_stack).max_width(980.0).width(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::End)
                    .padding(Padding {
                        top: 0.0,
                        right: 24.0,
                        bottom: 22.0,
                        left: 24.0,
                    }),
            );
    }

    container(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn find_adjacent_episodes<'a>(
    episodes: &'a [MediaItem],
    active_id: Option<&'a str>,
) -> (Option<&'a MediaItem>, Option<&'a MediaItem>) {
    let Some(id) = active_id else {
        return (None, None);
    };
    let Some(idx) = episodes.iter().position(|e| e.id == id) else {
        return (None, None);
    };
    (idx.checked_sub(1).and_then(|i| episodes.get(i)), episodes.get(idx + 1))
}

fn build_player_popover<'a>(s: &ViewState<'a>, p: PeekPalette) -> Element<'a, Message> {
    let body: Element<'a, Message> = match s.player_popover {
        PlayerPopover::Speed => {
            let mut r = row![text("播放倍速").size(12).color(p.text_muted)]
                .spacing(6)
                .align_y(Alignment::Center);
            for spd in [0.75, 1.0, 1.25, 1.5, 2.0] {
                r = r.push(
                    button(text(format!("{spd:.2}x")).size(12).font(FONT_MONO))
                        .on_press(Message::PlayerSetSpeed(spd))
                        .style(pill_button_style(p, (s.player_speed - spd).abs() < 0.05, RADIUS_CAPSULE))
                        .padding([5, 12]),
                );
            }
            r.into()
        }
        PlayerPopover::Audio => {
            let tracks: Vec<&TrackInfo> = s.player_tracks.iter().filter(|t| t.kind == "audio").collect();
            let mut c = column![text("选择音轨").size(12).color(p.text_muted)].spacing(6);
            for t in tracks {
                let label = if !t.title.is_empty() {
                    t.title.clone()
                } else if !t.lang.is_empty() {
                    format!("{} ({})", t.lang, t.codec)
                } else {
                    format!("音轨 #{} ({})", t.id, t.codec)
                };
                c = c.push(
                    button(text(truncate_title(&label, 34)).size(12))
                        .on_press(Message::PlayerSelectAudio(t.id))
                        .style(pill_button_style(p, t.selected, RADIUS_BUTTON))
                        .padding([6, 12]),
                );
            }
            c.into()
        }
        PlayerPopover::Subtitles => {
            let tracks: Vec<&TrackInfo> = s.player_tracks.iter().filter(|t| t.kind == "sub").collect();
            let any_sub = tracks.iter().any(|t| t.selected);
            let mut c = column![
                text("选择字幕").size(12).color(p.text_muted),
                button(text("关闭字幕").size(12))
                    .on_press(Message::PlayerSelectSub(None))
                    .style(pill_button_style(p, !any_sub, RADIUS_BUTTON))
                    .padding([6, 12]),
            ]
            .spacing(6);
            for t in tracks {
                let label = if !t.title.is_empty() {
                    t.title.clone()
                } else if !t.lang.is_empty() {
                    format!("{} ({})", t.lang, t.codec)
                } else {
                    format!("字幕 #{} ({})", t.id, t.codec)
                };
                c = c.push(
                    button(text(truncate_title(&label, 34)).size(12))
                        .on_press(Message::PlayerSelectSub(Some(t.id)))
                        .style(pill_button_style(p, t.selected, RADIUS_BUTTON))
                        .padding([6, 12]),
                );
            }
            c.into()
        }
        PlayerPopover::None => Space::new().width(0).height(0).into(),
    };

    container(body)
        .padding([12, 16])
        .max_width(480.0)
        .style(move |_| smoked_panel_style(p, RADIUS_CARD))
        .into()
}

struct VideoProgram {
    is_sw_mode: bool,
    width: u32,
    height: u32,
    generation: u64,
    frame_seq: u64,
    nt_handles: [isize; 2],
    front_idx: usize,
    sw_rgba: Option<std::sync::Arc<Vec<u8>>>,
    letterbox_rgb: [f32; 3],
}

impl shader::Program<Message> for VideoProgram {
    type State = ();
    type Primitive = VideoSurfacePrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        VideoSurfacePrimitive {
            is_sw_mode: self.is_sw_mode,
            width: self.width,
            height: self.height,
            generation: self.generation,
            frame_seq: self.frame_seq,
            nt_handles: self.nt_handles,
            front_idx: self.front_idx,
            sw_rgba: self.sw_rgba.clone(),
            letterbox_rgb: self.letterbox_rgb,
            flip_y: false,
        }
    }
}
