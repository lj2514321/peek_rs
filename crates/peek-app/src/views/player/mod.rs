//! Immersive in-app player (`Page::Player`) rendered directly inside `iced_wgpu`'s `scene_tex`
//! so the Liquid Glass control island refracts live video frames. Recreates the original
//! `f:\embyplayer` `PlaybackControls` layering (`playback_page.dart:2795-3117`): video → error /
//! loading → top bar → bottom island (+ floating popovers and the diagnostics card).
//! Always uses the dark cinema HUD palette regardless of the light/dark browsing theme.

mod buttons;
pub mod hud;
mod island;
mod panels;
mod top_bar;

pub use hud::HudAnim;
pub use island::island_metrics;

use iced::widget::shader::{self, Shader};
use iced::widget::{button, column, container, mouse_area, opaque, row, stack, text, Space};
use iced::{Alignment, Background, Color, Element, Length, Padding, Rectangle};
use peek_gpu::{LoadingSpinnerPrimitive, VideoSurfacePrimitive};
use peek_mpv::TransportMode;

use crate::icons::{icon, Icon};
use crate::messages::Message;
use crate::theme::{PeekPalette, FONT_MONO, RADIUS_CAPSULE, RADIUS_STAGE};
use crate::views::ViewState;
use crate::widgets::hover_button::hover_btn;
use crate::widgets::slide::slide_y;

use buttons::{SPOTLIGHT, WHITE};

pub fn build_immersive_player_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    // The player room is a pure-black stage regardless of the M3 browsing mode.
    let p = PeekPalette::cinema();
    let snap = s.video_frame;
    let t = s.player_hud_t;
    let slide = s.player_hud_slide;

    let video_layer = Shader::new(VideoProgram {
        is_sw_mode: snap.mode == TransportMode::SoftwareUpload,
        width: snap.width,
        height: snap.height,
        generation: snap.generation,
        frame_seq: if snap.has_video_frame { snap.frame_seq } else { 0 },
        nt_handles: snap.nt_handles,
        front_idx: snap.front_idx,
        sw_rgba: snap.sw_rgba.clone(),
        // The original page background is pure black (`playback_page.dart:2708`).
        letterbox_rgb: [0.0, 0.0, 0.0],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let video_hit = mouse_area(video_layer)
        .on_press(Message::PlayerVideoClicked)
        .on_move(|_| Message::PlayerWakeHud);

    let mut layers = stack![video_hit];

    if let Some(err) = s.player_error {
        layers = layers.push(
            container(error_card(err, snap.mode, s, p))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        );
    } else if let Some(stage) = s.player_loading_stage {
        layers = layers.push(loading_overlay(stage, s, p));
    }

    if t >= 0.12 {
        let top = container(slide_y(-slide, top_bar::build_top_bar(s, t)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Start);

        let metrics = island_metrics(s.window_size.width, !s.player_episodes.is_empty());
        let mut bottom = column![].width(Length::Fill).align_x(Alignment::Center);
        if s.player_show_diag {
            bottom = bottom.push(
                container(panels::build_diag_card(s, t))
                    .width(Length::Fill)
                    .padding(Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: 10.0,
                        left: 0.0,
                    })
                    .align_x(Alignment::End),
            );
        }
        if let Some(popover) = panels::build_player_popover(s, t) {
            bottom = bottom.push(
                container(popover)
                    .width(Length::Fill)
                    .padding(Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: 10.0,
                        left: 0.0,
                    })
                    .align_x(Alignment::Center),
            );
        }
        bottom = bottom.push(island::build_island(s, t));

        let bottom = container(slide_y(slide, bottom))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: 0.0,
                right: metrics.outer_pad,
                bottom: if metrics.compact { 10.0 } else { 20.0 },
                left: metrics.outer_pad,
            })
            .align_x(Alignment::Center)
            .align_y(Alignment::End);

        layers = layers.push(top).push(bottom);
    }

    container(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// `PlaybackErrorCard` (`playback_status_overlays.dart:31-73`): centred smoked card with the
/// message and `关闭提示 / 返回详情` actions; peek-rs keeps its retry affordance.
fn error_card<'a>(
    err: &'a str,
    mode: TransportMode,
    s: &ViewState<'a>,
    p: PeekPalette,
) -> Element<'a, Message> {
    container(
        column![
            icon(Icon::Alert, 28.0, p.danger),
            text("播放器无法继续播放").size(18).font(crate::theme::FONT_DISPLAY).color(WHITE),
            text(err).size(13).color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
            text(format!(
                "当前帧传输模式：{}  |  后端：{}",
                mode.label(),
                s.backend.backend.to_ascii_uppercase()
            ))
            .size(11)
            .font(FONT_MONO)
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.65)),
            Space::new().height(6),
            row![
                hover_btn(
                    button(text("重试播放").size(13))
                        .on_press(Message::PlayerRetry)
                        .style(|_, _| button::Style {
                            background: Some(Background::Color(Color::TRANSPARENT)),
                            border: iced::Border {
                                color: Color::from_rgba(1.0, 1.0, 1.0, 0.28),
                                width: 1.0,
                                radius: RADIUS_CAPSULE.into(),
                            },
                            ..Default::default()
                        })
                        .padding([9, 22]),
                ),
                hover_btn(
                    button(text("返回上一页").size(13).color(buttons::ON_SPOTLIGHT))
                        .on_press(Message::PlayerStop)
                        .style(|_, _| button::Style {
                            background: Some(Background::Color(SPOTLIGHT)),
                            border: iced::Border {
                                radius: RADIUS_CAPSULE.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .padding([9, 20]),
                ),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center),
        ]
        .spacing(10.0)
        .align_x(Alignment::Center)
        .padding(28.0),
    )
    .max_width(460.0)
    .style(move |_| crate::theme::smoked_panel_style(p, 20.0))
    .into()
}

/// Loading stage overlay; phase two replaces it with the original's `正在缓冲` glass pill.
fn loading_overlay<'a>(stage: &'a str, s: &ViewState<'a>, p: PeekPalette) -> Element<'a, Message> {
    let phase = s.motion.skeleton_phase;
    let breathe = 0.62 + 0.38 * (phase * 1.4).sin().abs();
    let arc_len = 2.0 + 1.45 * (phase * 0.7).sin().abs();
    let spinner = Shader::new(LoadingSpinnerProgram {
        phase,
        stroke: 2.6,
        arc_len,
        color: [SPOTLIGHT.r, SPOTLIGHT.g, SPOTLIGHT.b, 0.96],
        track: [1.0, 1.0, 1.0, 0.14],
    })
    .width(Length::Fixed(46.0))
    .height(Length::Fixed(46.0));

    let title_label = crate::views::truncate_title(s.active_title.unwrap_or("播放器"), 40);
    let loader = container(
        column![
            spinner,
            Space::new().height(10.0),
            text(title_label)
                .size(16)
                .color(Color::from_rgba(0.96, 0.95, 0.92, 0.92)),
            text(stage).size(12).color(Color { a: breathe, ..p.text_secondary }),
        ]
        .spacing(6.0)
        .align_x(Alignment::Center),
    )
    .padding([18.0, 24.0])
    .style(move |_| crate::theme::smoked_panel_style(p, RADIUS_STAGE));

    opaque(
        container(loader)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .into()
}

struct LoadingSpinnerProgram {
    phase: f32,
    stroke: f32,
    arc_len: f32,
    color: [f32; 4],
    track: [f32; 4],
}

impl shader::Program<Message> for LoadingSpinnerProgram {
    type State = ();
    type Primitive = LoadingSpinnerPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        LoadingSpinnerPrimitive {
            phase: self.phase,
            stroke: self.stroke,
            arc_len: self.arc_len,
            color: self.color,
            track: self.track,
        }
    }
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
