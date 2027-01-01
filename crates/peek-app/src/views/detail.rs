//! Cinema Media Detail page:
//! - Full-bleed `backdrop_uri` atmosphere with theme-aware scrims & `0.28×` scroll parallax
//! - Frameless Hero (exact `poster_rect` landing for Scheme A flight, spec/genre pills, tagline,
//!   resume progress bar, Play / Play from Start CTAs, `44×44` Favorite & Played medallions)
//! - Optional 16:9 horizontal Episode rail (`rail_episodes`) with season selector
//! - 3:2 `剧情简介 + 标签` & `媒体规格档案` Bento (with live multi-version source switcher)
//! - Optional horizontal `章节速跳` jump strip (`rail_chapters`)
//! - Horizontal 1:1 `演职员阵容` portrait rail (`rail_cast`)
//! - `相似推荐` rail (`rail_similar`)

use std::time::Duration;

use iced::widget::image::Handle;
use iced::widget::shader::{self, Shader};
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, stack, text, tooltip, Id, Space,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Rectangle,
    Shadow, Size, Vector,
};
use peek_domain::{MediaItem, MediaItemKind, MediaSourceInfo, MediaStream};
use peek_gpu::DetailBackdropPrimitive;

use crate::icons::{icon, Icon};
use crate::image_cache::cache_key_for_url;
use crate::messages::Message;
use crate::motion::{FRect, PosterSource};
use crate::theme::{
    badge_style, panel_style, pill_button_style, primary_cta_style, smoked_panel_style,
    PeekPalette, DETAIL_MAX_WIDTH, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_CAPSULE,
    RADIUS_CARD, RADIUS_STAGE,
};
use crate::views::cards::{
    card_size_control, floating_rail_chrome, placeholder_box, poster_grid, section_rail,
};
use crate::views::{format_ms, truncate_for_width, ViewState};
use crate::widgets::controls::{meta_pill, page_header};
use crate::widgets::hover_card::PeekHoverCard;
use crate::widgets::smooth_scroll::OverscrollTranslate;

const HERO_TOP_INSET: f32 = 16.0;
const BACKDROP_HEIGHT: f32 = 560.0;
const OVERVIEW_COLLAPSE_CHARS: usize = 220;

#[derive(Debug, Clone, Copy)]
pub(super) struct DetailHeroLayout {
    pub stacked: bool,
    pub poster_w: f32,
    pub poster_h: f32,
}

impl DetailHeroLayout {
    pub(super) fn for_width(window_width: f32) -> Self {
        let padding = super::shell::content_padding(window_width, 0.0);
        let stacked = window_width < 880.0;
        let avail = (window_width - padding.left - padding.right).min(DETAIL_MAX_WIDTH);
        let poster_w = if stacked {
            176.0
        } else {
            (avail * 0.22).clamp(220.0, 264.0).round()
        };
        let poster_h = (poster_w * 1.5).round();
        Self {
            stacked,
            poster_w,
            poster_h,
        }
    }
}

pub fn poster_rect(window_width: f32, scroll_y: f32) -> FRect {
    let padding = super::shell::content_padding(window_width, 0.0);
    let available = window_width - padding.left - padding.right;
    let layout = DetailHeroLayout::for_width(window_width);
    FRect {
        x: padding.left + (available - DETAIL_MAX_WIDTH).max(0.0) * 0.5,
        y: padding.top + HERO_TOP_INSET - scroll_y,
        w: layout.poster_w,
        h: layout.poster_h,
    }
}

fn stage_row<'a>(
    layout: DetailHeroLayout,
    poster: Element<'a, Message>,
    info: Element<'a, Message>,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if layout.stacked {
        column![poster, info]
            .spacing(20)
            .align_x(Alignment::Start)
            .into()
    } else {
        // Keep vertical alignment at Start so the poster stays locked to `poster_rect`
        // regardless of tagline/genre/resume height.
        row![poster, info]
            .spacing(36)
            .align_y(Alignment::Start)
            .into()
    };
    container(body)
        .width(Length::Fill)
        .padding(Padding {
            top: HERO_TOP_INSET,
            right: 0.0,
            bottom: 8.0,
            left: 0.0,
        })
        .into()
}

/// Full-bleed atmospheric backdrop rendered with GPU premultiplied-alpha feathering
/// strictly over `AmbientBackdrop` and behind `scrolled_body` (zero horizontal seam).
pub fn build_detail_backdrop<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let bg_handle = s.detail_item.and_then(|item| {
        item.backdrop_uri
            .as_ref()
            .and_then(|u| s.images.get(&cache_key_for_url(u)))
            .or_else(|| {
                item.image_uri
                    .as_ref()
                    .and_then(|u| s.images.get(&cache_key_for_url(u)))
            })
            .cloned()
    });

    Shader::new(DetailBackdropProgram {
        handle: bg_handle,
        scroll_y: s.current_scroll_y,
        is_light: s.palette.is_light,
        stage_height: BACKDROP_HEIGHT,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

struct DetailBackdropProgram {
    handle: Option<Handle>,
    scroll_y: f32,
    is_light: bool,
    stage_height: f32,
}

impl shader::Program<Message> for DetailBackdropProgram {
    type State = ();
    type Primitive = DetailBackdropPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        DetailBackdropPrimitive {
            handle: self.handle.clone(),
            scroll_y: self.scroll_y,
            is_light: self.is_light,
            stage_height: self.stage_height,
        }
    }
}

// Both layers use the latest decoded poster, falling back to the card image
// while a higher-resolution detail image is still loading.
fn poster_handle(s: &ViewState<'_>, id: &str) -> Option<Handle> {
    s.detail_item
        .filter(|item| item.id == id)
        .and_then(|item| item.image_uri.as_ref())
        .and_then(|uri| s.images.get(&cache_key_for_url(uri)))
        .or_else(|| {
            s.motion
                .poster_flight
                .as_ref()
                .filter(|flight| flight.item_id == id)
                .and_then(|flight| flight.handle.as_ref())
        })
        .cloned()
}

pub(super) fn poster_art<'a>(
    s: &ViewState<'_>,
    id: &str,
    label: &'a str,
    size: Size,
    radius: f32,
) -> Element<'a, Message> {
    if let Some(handle) = poster_handle(s, id) {
        poster_image(handle, size, radius)
    } else {
        placeholder_box(size.width, size.height, label, s.palette)
    }
}

fn poster_image<'a>(handle: Handle, size: Size, radius: f32) -> Element<'a, Message> {
    image(handle)
        .width(Length::Fixed(size.width))
        .height(Length::Fixed(size.height))
        .content_fit(ContentFit::Cover)
        .border_radius(radius)
        .into()
}

pub fn build_person_works_page<'a>(s: &ViewState<'a>, person: &'a MediaItem) -> Element<'a, Message> {
    let p = s.palette;
    let avail_w = super::shell::browse_avail_width(s.window_size.width);
    let size_ctl = card_size_control(
        avail_w,
        s.settings.card_width_px,
        s.window_size.width < 960.0,
        p,
    );
    column![
        page_header(
            "FILMOGRAPHY",
            &person.name,
            Some(format!("共 {} 部作品", s.person_works.len())),
            Some(size_ctl),
            p,
        ),
        poster_grid(
            s.person_works,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Grid),
            p,
            avail_w,
            s.settings.card_width_px,
            false,
            s.lib_selected,
        ),
    ]
    .spacing(18)
    .into()
}

fn active_media_source<'a>(item: &'a MediaItem, selected_id: Option<&str>) -> Option<&'a MediaSourceInfo> {
    selected_id
        .and_then(|sid| item.media_sources.iter().find(|s| s.id == sid))
        .or_else(|| item.media_sources.first())
}

pub fn build_detail_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let Some(item) = s.detail_item else {
        return container(text("未选择影片").color(p.text_secondary))
            .padding(24)
            .into();
    };
    let layout = DetailHeroLayout::for_width(s.window_size.width);
    let active_src = active_media_source(item, s.detail_selected_source);

    let mut col = column![build_hero_stage(s, item, layout, active_src)].spacing(24);

    if !s.detail_seasons.is_empty() || !s.detail_episodes.is_empty() {
        col = col.push(build_episodes_section(s));
    }

    col = col.push(build_overview_specs_bento(s, item, active_src));

    if !item.chapters.is_empty() {
        col = col.push(build_chapters_section(s, item));
    }

    if !item.people.is_empty() {
        col = col.push(build_cast_section(s, item));
    }

    if !s.detail_similar.is_empty() {
        col = col.push(section_rail(
            "rail_similar",
            "相似推荐",
            s.detail_similar,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Rail("rail_similar")),
            p,
            s.window_size.width,
            s.settings.card_width_px.clamp(128.0, 200.0),
            s.rail_offsets.get("rail_similar").copied().unwrap_or(0.0),
            s.rail_max_extents.get("rail_similar").copied(),
            s.shift_held,
        ));
    }

    if s.detail_loading {
        col = col.push(text("正在补全影片详情...").size(12).color(p.text_muted));
    }

    col.into()
}

fn build_hero_stage<'a>(
    s: &ViewState<'a>,
    item: &'a MediaItem,
    layout: DetailHeroLayout,
    active_src: Option<&'a MediaSourceInfo>,
) -> Element<'a, Message> {
    let p = s.palette;
    let in_flight = s.motion.active_flight().is_some_and(|f| f.item_id == item.id);
    let poster_size = Size::new(layout.poster_w, layout.poster_h);

    let poster: Element<'a, Message> = if in_flight {
        Space::new().width(poster_size.width).height(poster_size.height).into()
    } else {
        container(poster_art(s, &item.id, &item.name, poster_size, RADIUS_CARD))
            .style(move |_| iced::widget::container::Style {
                border: Border {
                    color: if p.is_light {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.65)
                    } else {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.26)
                    },
                    width: 1.2,
                    radius: RADIUS_CARD.into(),
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, if p.is_light { 0.22 } else { 0.46 }),
                    offset: Vector::new(0.0, 16.0),
                    blur_radius: 32.0,
                },
                ..Default::default()
            })
            .into()
    };

    let mut meta_pills: Vec<Element<'a, Message>> = Vec::new();
    if let Some(src) = active_src {
        let res = src.resolution_label();
        if !res.is_empty() {
            meta_pills.push(
                container(text(res).size(10.5).font(FONT_MONO).color(p.accent_light))
                    .padding([3, 9])
                    .style(move |_| {
                        badge_style(p.accent_soft, Color { a: 0.45, ..p.accent }, RADIUS_BADGE)
                    })
                    .into(),
            );
        }
        if let Some(vr) = &src.video_range {
            meta_pills.push(
                container(text(vr.to_ascii_uppercase()).size(10.5).font(FONT_MONO).color(p.rating_gold))
                    .padding([3, 9])
                    .style(move |_| {
                        badge_style(
                            Color { a: 0.16, ..p.rating_gold },
                            Color { a: 0.48, ..p.rating_gold },
                            RADIUS_BADGE,
                        )
                    })
                    .into(),
            );
        }
    }
    meta_pills.push(meta_pill(item.kind.label().to_string(), p, None));
    if let Some(y) = item.production_year {
        meta_pills.push(meta_pill(y.to_string(), p, None));
    }
    if let Some(or) = &item.official_rating {
        meta_pills.push(meta_pill(or.clone(), p, Some(p.text_secondary)));
    }
    if let Some(r) = item.community_rating {
        meta_pills.push(meta_pill(format!("★ {r:.1}"), p, Some(p.rating_gold)));
    }
    if let Some(ms) = item.run_time_ms {
        if ms >= 60_000 {
            meta_pills.push(meta_pill(format!("{} 分钟", ms / 60_000), p, Some(p.text_muted)));
        }
    }
    if let Some(c) = active_src.and_then(|src| src.container.as_ref()).or(item.container.as_ref()) {
        if let Some(first) = c.split(',').next().filter(|t| !t.trim().is_empty()) {
            meta_pills.push(meta_pill(first.trim().to_ascii_uppercase(), p, Some(p.projector_sky)));
        }
    }
    let meta = row(meta_pills).spacing(8).wrap().vertical_spacing(8);

    let char_len = item.name.chars().count();
    let title_size = if layout.stacked {
        if char_len > 36 { 22.0 } else { 26.0 }
    } else if char_len > 38 {
        24.0
    } else if char_len > 18 {
        28.0
    } else {
        34.0
    };
    let mut info = column![
        meta,
        text(item.name.as_str())
            .size(title_size)
            .font(FONT_DISPLAY)
            .color(p.text_primary),
    ]
    .spacing(12)
    .width(Length::Fill);

    if let Some(tagline) = item.tagline.as_deref().filter(|t| !t.trim().is_empty()) {
        info = info.push(
            row![
                container(Space::new().width(Length::Fixed(3.0)).height(Length::Fixed(18.0)))
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.accent)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                text(tagline).size(14.5).color(p.text_secondary),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }

    if !item.genres.is_empty() {
        let genre_chips: Vec<Element<'a, Message>> = item
            .genres
            .iter()
            .take(8)
            .map(|g| {
                button(text(g).size(11.5))
                    .on_press(Message::DetailSearchTag(g.clone()))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([4, 12])
                    .into()
            })
            .collect();
        info = info.push(row(genre_chips).spacing(8).wrap().vertical_spacing(6));
    }

    let resumable = item.resume_position_ms > 0;
    if resumable {
        if let Some(dur) = item.run_time_ms.filter(|&d| d > 0) {
            let pct = (item.resume_position_ms as f32 / dur as f32).clamp(0.03, 1.0);
            let rem_min = dur.saturating_sub(item.resume_position_ms) / 60_000;
            let bar_w = if layout.stacked { 260.0 } else { 320.0 };
            let progress_bar = container(
                container(Space::new().width(Length::Fixed(bar_w * pct)).height(Length::Fixed(3.5)))
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.accent)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            )
            .width(Length::Fixed(bar_w))
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(p.track_bg)),
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
            info = info.push(
                column![
                    progress_bar,
                    text(format!(
                        "已观看 {} / {} · 剩余 {} 分钟",
                        format_ms(item.resume_position_ms),
                        format_ms(dur),
                        rem_min
                    ))
                    .size(11.5)
                    .font(FONT_MONO)
                    .color(p.text_muted),
                ]
                .spacing(6),
            );
        }
    }

    let play_label = if resumable { "继续播放" } else { "立即播放" };
    let mut actions = row![
        button(
            row![icon(Icon::Play, 15.0, p.on_accent), text(play_label).size(14)]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .on_press(Message::TriggerPlayPlaceholder(item.clone()))
        .style(primary_cta_style(p, RADIUS_CAPSULE))
        .padding([12, 28]),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    if resumable {
        actions = actions.push(
            button(
                row![icon(Icon::Refresh, 14.0, p.text_primary), text("从头播放").size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::DetailPlayFromStart(item.clone()))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([11, 18]),
        );
    }

    actions = actions
        .push(action_medallion_btn(
            if item.favorite { Icon::HeartFilled } else { Icon::Heart },
            if item.favorite { "取消收藏" } else { "加入收藏" },
            item.favorite,
            p.favorite_rose,
            Message::ToggleFavorite(item.clone()),
            p,
        ))
        .push(action_medallion_btn(
            Icon::Check,
            if item.played { "标记为未看" } else { "标记为已看" },
            item.played,
            p.success,
            Message::DetailTogglePlayed,
            p,
        ));

    info = info.push(Space::new().height(4)).push(actions);
    let info_padded: Element<'a, Message> = container(info)
        .width(Length::Fill)
        .padding(Padding {
            top: if layout.stacked { 0.0 } else { 8.0 },
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .into();

    stage_row(layout, poster, info_padded)
}

fn action_medallion_btn<'a>(
    glyph: Icon,
    label: &'a str,
    active: bool,
    active_color: Color,
    msg: Message,
    p: PeekPalette,
) -> Element<'a, Message> {
    let fg = if active { active_color } else { p.text_primary };
    let btn = button(
        container(icon(glyph, 17.0, fg))
            .width(Length::Fixed(44.0))
            .height(Length::Fixed(44.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(msg)
    .padding(0)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if active {
            Color {
                a: if hovered { 0.28 } else { 0.18 },
                ..active_color
            }
        } else if p.is_light {
            Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.90 } else { 0.60 })
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.20 } else { 0.10 })
        };
        let border_col = if active {
            Color { a: 0.58, ..active_color }
        } else if p.is_light {
            Color::from_rgba(0.18, 0.20, 0.22, if hovered { 0.20 } else { 0.10 })
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.28 } else { 0.16 })
        };
        button::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: border_col,
                width: 1.0,
                radius: 22.0.into(),
            },
            shadow: if hovered {
                Shadow {
                    color: p.shadow_color,
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 12.0,
                }
            } else {
                Shadow::default()
            },
            ..Default::default()
        }
    });

    tooltip(
        btn,
        container(
            text(label)
                .size(12)
                .font(FONT_DISPLAY)
                .color(p.text_primary),
        )
        .padding([5, 10]),
        tooltip::Position::Top,
    )
    .gap(8)
    .padding(0)
    .delay(Duration::from_millis(40))
    .style(move |_| smoked_panel_style(p, 10.0))
    .into()
}

fn build_episodes_section<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let rail_id: &'static str = "rail_episodes";
    let scroll_x = s.rail_offsets.get(rail_id).copied().unwrap_or(0.0);
    let card_w = 268.0_f32;
    let thumb_h = 151.0_f32;
    let rail_h = thumb_h + 76.0;
    let strip_w = s.detail_episodes.len() as f32 * (card_w + 14.0);
    let vis_w = (s.window_size.width - 112.0).min(DETAIL_MAX_WIDTH - 48.0).max(320.0);
    let max_scroll = s
        .rail_max_extents
        .get(rail_id)
        .copied()
        .unwrap_or((strip_w - vis_w).max(0.0));
    let step_dx = (vis_w * 0.78).clamp(380.0, 960.0);

    let header = row![
        icon(Icon::Library, 18.0, p.accent),
        text("剧集选集").size(18).font(FONT_DISPLAY).color(p.text_primary),
        text(format!("本季 {} 集", s.detail_episodes.len()))
            .size(12)
            .font(FONT_MONO)
            .color(p.text_muted),
        Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut body = column![header].spacing(14);
    if s.detail_seasons.len() > 1 {
        let tabs: Vec<Element<'a, Message>> = s
            .detail_seasons
            .iter()
            .map(|sea| {
                let active = s.detail_selected_season == Some(sea.id.as_str());
                button(text(&sea.name).size(12))
                    .on_press(Message::DetailSelectSeason(sea.id.clone()))
                    .style(pill_button_style(p, active, RADIUS_CAPSULE))
                    .padding([6, 14])
                    .into()
            })
            .collect();
        body = body.push(row(tabs).spacing(8).wrap().vertical_spacing(6));
    }

    let mut strip = row![].spacing(14);
    for ep in s.detail_episodes {
        let thumb_handle = ep
            .backdrop_uri
            .as_ref()
            .and_then(|u| s.images.get(&cache_key_for_url(u)))
            .or_else(|| {
                ep.image_uri
                    .as_ref()
                    .and_then(|u| s.images.get(&cache_key_for_url(u)))
            })
            .cloned();

        let art: Element<'a, Message> = if let Some(h) = thumb_handle {
            image(h)
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(thumb_h))
                .content_fit(ContentFit::Cover)
                .border_radius(RADIUS_CARD - 2.0)
                .into()
        } else {
            placeholder_box(card_w, thumb_h, &ep.name, p)
        };

        let ep_badge: Element<'a, Message> = if let Some(n) = ep.index_number {
            container(text(format!("E{n:02}")).size(10.5).font(FONT_MONO).color(Color::WHITE))
                .padding([2, 7])
                .style(|_| badge_style(Color::from_rgba(0.0, 0.0, 0.0, 0.68), Color::from_rgba(1.0, 1.0, 1.0, 0.16), 6.0))
                .into()
        } else {
            Space::new().width(0).height(0).into()
        };

        let played_badge: Element<'a, Message> = if ep.played {
            container(icon(Icon::Check, 11.0, p.success))
                .width(Length::Fixed(22.0))
                .height(Length::Fixed(22.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| badge_style(p.card_badge_bg, p.tonal_border, 11.0))
                .into()
        } else {
            Space::new().width(0).height(0).into()
        };

        let play_circle = container(icon(Icon::Play, 15.0, Color::WHITE))
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_| iced::widget::container::Style {
                background: Some(Background::Color(Color::from_rgba(0.06, 0.07, 0.09, 0.56))),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.42),
                    width: 1.0,
                    radius: 19.0.into(),
                },
                ..Default::default()
            });

        let progress_strip: Element<'a, Message> = if let Some(dur) = ep.run_time_ms.filter(|&d| d > 0) {
            if ep.resume_position_ms > 0 {
                let pct = (ep.resume_position_ms as f32 / dur as f32).clamp(0.04, 1.0);
                container(
                    container(Space::new().width(Length::Fixed((card_w - 12.0) * pct)).height(Length::Fixed(3.0)))
                        .style(move |_| iced::widget::container::Style {
                            background: Some(Background::Color(p.accent)),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                )
                .width(Length::Fixed(card_w - 12.0))
                .style(|_| iced::widget::container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .into()
            } else {
                Space::new().width(0).height(0).into()
            }
        } else {
            Space::new().width(0).height(0).into()
        };

        let thumb = container(stack![
            art,
            container(Space::new().width(Length::Fixed(card_w)).height(Length::Fixed(thumb_h)))
                .style(|_| iced::widget::container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.16))),
                    border: Border {
                        radius: (RADIUS_CARD - 2.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            container(play_circle)
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(thumb_h))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            container(ep_badge).padding(8).align_x(Alignment::Start),
            container(played_badge)
                .width(Length::Fixed(card_w))
                .padding(8)
                .align_x(Alignment::End),
            container(progress_strip)
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(thumb_h))
                .padding([0, 6])
                .align_y(Alignment::End),
        ])
        .width(Length::Fixed(card_w))
        .height(Length::Fixed(thumb_h));

        let dur_txt = ep
            .run_time_ms
            .filter(|&ms| ms >= 60_000)
            .map(|ms| format!("{} 分钟", ms / 60_000))
            .unwrap_or_else(|| "单集".into());
        let excerpt = ep
            .overview
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| truncate_for_width(t, card_w - 60.0, 11.0))
            .unwrap_or_default();
        let sub_line = if excerpt.is_empty() {
            dur_txt
        } else {
            format!("{dur_txt} · {excerpt}")
        };

        let follow_t = s.motion.card_follow_t(&ep.id);
        let card = button(
            column![
                thumb,
                container(
                    text(truncate_for_width(&ep.name, card_w - 4.0, 13.0))
                        .size(13)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(p.text_primary),
                )
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(19.0))
                .align_y(Alignment::Center)
                .clip(true),
                container(
                    text(truncate_for_width(&sub_line, card_w - 4.0, 11.0))
                        .size(11)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(p.text_muted),
                )
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(16.0))
                .align_y(Alignment::Center)
                .clip(true),
            ]
            .spacing(6),
        )
        .on_press(Message::TriggerPlayPlaceholder(ep.clone()))
        .padding(4)
        .style(move |_, _status| {
            // Trailing hover progress: the fill glides in behind the scale instead of snapping.
            let t = follow_t.clamp(0.0, 1.0);
            button::Style {
                background: Some(Background::Color(Color {
                    a: p.tonal_surface_elevated.a * t,
                    ..p.tonal_surface_elevated
                })),
                border: Border {
                    color: Color { a: 0.55 * t, ..p.accent },
                    width: 1.0,
                    radius: RADIUS_CARD.into(),
                },
                ..Default::default()
            }
        });

        let ep_hover_t = s.motion.card_hover_t(&ep.id);
        let ep_press_t = s.motion.card_press_t(&ep.id);
        let ep_scale = 1.0 + 0.035 * ep_hover_t - 0.065 * ep_press_t;
        let ep_enter_id = ep.id.clone();
        let card_el = mouse_area(PeekHoverCard::new(ep_scale, ep.id.clone(), card))
            .on_enter(Message::CardHovered(Some(ep_enter_id)))
            .on_exit(Message::CardHovered(None));
        strip = strip.push(card_el);
    }

    let scroller = scrollable(OverscrollTranslate::horizontal(
        s.motion.rail_overscroll(rail_id),
        container(strip).padding(Padding {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        }),
    ))
    .id(Id::new(rail_id))
    .on_scroll(move |vp| Message::RailScrolled {
        rail_id,
        x: vp.absolute_offset().x,
        max_x: (vp.content_bounds().width - vp.bounds().width).max(0.0),
    })
    .direction(scrollable::Direction::Horizontal(
        scrollable::Scrollbar::new().width(0).scroller_width(0),
    ));

    let rail = floating_rail_chrome(
        rail_id,
        scroller.into(),
        scroll_x,
        max_scroll,
        rail_h,
        12.0 + thumb_h * 0.5,
        42.0,
        step_dx,
        s.motion.rail_overscroll(rail_id),
        s.motion.rail_hover_t(rail_id),
        s.shift_held,
        p,
    );
    body = body.push(rail);

    container(body)
        .padding(24)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_STAGE))
        .into()
}

fn build_overview_specs_bento<'a>(
    s: &ViewState<'a>,
    item: &'a MediaItem,
    active_src: Option<&'a MediaSourceInfo>,
) -> Element<'a, Message> {
    let p = s.palette;
    let is_wide = s.window_size.width >= 880.0;

    // --- Left: Expandable Overview + Clickable Tags ---
    let raw_overview = item
        .overview
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("服务器暂未提供简介。");
    let is_long = raw_overview.chars().count() > OVERVIEW_COLLAPSE_CHARS;
    let shown_overview = if is_long && !s.detail_overview_expanded {
        let head: String = raw_overview.chars().take(OVERVIEW_COLLAPSE_CHARS).collect();
        format!("{head}…")
    } else {
        raw_overview.to_string()
    };

    let mut overview_col = column![
        row![
            icon(Icon::Info, 18.0, p.accent),
            text("剧情简介").size(18).font(FONT_DISPLAY).color(p.text_primary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(shown_overview).size(14).color(p.text_secondary),
    ]
    .spacing(12);

    if is_long {
        overview_col = overview_col.push(
            button(
                text(if s.detail_overview_expanded {
                    "收起简介 ↑"
                } else {
                    "展开全部简介 ↓"
                })
                .size(12.5)
                .color(p.accent_light),
            )
            .on_press(Message::DetailToggleOverviewExpanded)
            .padding([4, 2])
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            }),
        );
    }

    if !item.tags.is_empty() {
        let chips: Vec<Element<'a, Message>> = item
            .tags
            .iter()
            .take(24)
            .map(|tag| {
                button(text(tag).size(11.5))
                    .on_press(Message::DetailSearchTag(tag.clone()))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 12])
                    .into()
            })
            .collect();
        overview_col = overview_col
            .push(Space::new().height(4))
            .push(
                container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                    move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.tonal_border)),
                        ..Default::default()
                    },
                ),
            )
            .push(
                row![
                    text("媒体标签").size(13).font(FONT_DISPLAY).color(p.text_primary),
                    text(format!("({})", item.tags.len()))
                        .size(11.5)
                        .font(FONT_MONO)
                        .color(p.text_muted),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .push(row(chips).spacing(8).wrap().vertical_spacing(8));
    }

    let overview_card = container(overview_col)
        .padding(24)
        .width(if is_wide {
            Length::FillPortion(3)
        } else {
            Length::Fill
        })
        .style(move |_| panel_style(p, RADIUS_STAGE));

    // --- Right: Media Specs Archive + Multi-Version Source Switcher ---
    let mut specs_col = column![
        row![
            icon(Icon::Diagnostics, 18.0, p.accent),
            text("媒体规格档案").size(18).font(FONT_DISPLAY).color(p.text_primary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12);

    if item.media_sources.len() > 1 {
        let selected_id = active_src.map(|s| s.id.as_str()).unwrap_or("");
        let version_pills: Vec<Element<'a, Message>> = item
            .media_sources
            .iter()
            .map(|src| {
                let is_sel = src.id == selected_id;
                let mut parts = Vec::new();
                let res = src.resolution_label();
                if !res.is_empty() {
                    parts.push(res.to_string());
                }
                if let Some(vc) = &src.video_codec {
                    parts.push(vc.to_ascii_uppercase());
                }
                if let Some(sz) = src.file_size {
                    parts.push(format_bytes(sz));
                }
                let sub = parts.join(" · ");
                let content = column![
                    row![
                        if is_sel {
                            icon(Icon::Check, 12.0, p.accent_light)
                        } else {
                            icon(Icon::Library, 12.0, p.text_muted)
                        },
                        text(truncate_for_width(&src.name, 190.0, 12.0))
                            .size(12)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(if is_sel { p.accent_light } else { p.text_primary }),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                    text(sub).size(10.5).font(FONT_MONO).color(p.text_muted),
                ]
                .spacing(2);
                button(content)
                    .on_press(Message::DetailSelectMediaSource(src.id.clone()))
                    .style(pill_button_style(p, is_sel, RADIUS_CARD - 4.0))
                    .padding([8, 12])
                    .into()
            })
            .collect();
        specs_col = specs_col
            .push(
                text(format!("版本切换（{} 个规格源）", item.media_sources.len()))
                    .size(12)
                    .color(p.text_muted),
            )
            .push(row(version_pills).spacing(8).wrap().vertical_spacing(8))
            .push(
                container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                    move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.tonal_border)),
                        ..Default::default()
                    },
                ),
            );
    }

    let width = active_src.and_then(|src| src.width).or(item.width);
    let height = active_src.and_then(|src| src.height).or(item.height);
    let vcodec = active_src.and_then(|src| src.video_codec.as_deref()).or(item.video_codec.as_deref());
    let vrange = active_src.and_then(|src| src.video_range.as_deref());
    let bitrate = active_src.and_then(|src| src.bitrate).or(item.bitrate);
    let container_fmt = active_src.and_then(|src| src.container.as_deref()).or(item.container.as_deref());
    let file_size = active_src.and_then(|src| src.file_size).or(item.file_size);
    let path = active_src.and_then(|src| src.path.as_deref()).or(item.source_path.as_deref());
    let audio_sum = active_src.and_then(|src| summarize_streams(&src.streams, "Audio"));
    let sub_sum = active_src.and_then(|src| summarize_streams(&src.streams, "Subtitle"));

    let mut spec_rows: Vec<(&'static str, String)> = Vec::new();
    if let (Some(w), Some(h)) = (width, height) {
        let tag = if w >= 3600 || h >= 2000 { " (4K UHD)" } else { "" };
        spec_rows.push(("画面分辨率", format!("{w} × {h}{tag}")));
    }
    if let Some(vc) = vcodec {
        let mut s_val = vc.to_ascii_uppercase();
        if let Some(vr) = vrange {
            s_val.push_str(&format!(" · {}", vr.to_ascii_uppercase()));
        }
        spec_rows.push(("视频编码", s_val));
    }
    if let Some(a) = audio_sum {
        spec_rows.push(("音频轨道", a));
    } else if let Some(ac) = active_src.and_then(|src| src.audio_codec.as_deref()) {
        spec_rows.push(("音频编码", ac.to_ascii_uppercase()));
    }
    if let Some(sub) = sub_sum {
        spec_rows.push(("字幕轨道", sub));
    }
    if let Some(br) = bitrate.filter(|&b| b > 0) {
        spec_rows.push(("总码率", format!("{:.1} Mbps", br as f64 / 1_000_000.0)));
    }
    if let Some(c) = container_fmt {
        if let Some(first) = c.split(',').next().filter(|t| !t.trim().is_empty()) {
            spec_rows.push(("封装格式", first.trim().to_ascii_uppercase()));
        }
    }
    if let Some(sz) = file_size {
        spec_rows.push(("文件大小", format_bytes(sz)));
    }
    if let Some(fp) = path {
        spec_rows.push((
            if item.is_local() { "本地路径" } else { "服务端路径" },
            truncate_for_width(fp, 240.0, 11.5),
        ));
    }
    if spec_rows.is_empty() {
        spec_rows.push((
            "媒体来源",
            if item.is_local() {
                "本地媒体文件".into()
            } else {
                "流媒体服务器源".into()
            },
        ));
    }

    for (idx, (label, value)) in spec_rows.into_iter().enumerate() {
        if idx > 0 {
            specs_col = specs_col.push(
                container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                    move |_| iced::widget::container::Style {
                        background: Some(Background::Color(Color {
                            a: p.tonal_border.a * 0.65,
                            ..p.tonal_border
                        })),
                        ..Default::default()
                    },
                ),
            );
        }
        specs_col = specs_col.push(
            row![
                text(label).size(12).color(p.text_muted),
                Space::new().width(Length::Fill),
                text(value)
                    .size(12)
                    .font(FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(p.text_primary),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }

    let specs_card = container(specs_col)
        .padding(24)
        .width(if is_wide {
            Length::FillPortion(2)
        } else {
            Length::Fill
        })
        .style(move |_| panel_style(p, RADIUS_STAGE));

    if is_wide {
        row![overview_card, specs_card]
            .spacing(20)
            .align_y(Alignment::Start)
            .into()
    } else {
        column![overview_card, specs_card].spacing(18).into()
    }
}

fn build_chapters_section<'a>(s: &ViewState<'a>, item: &'a MediaItem) -> Element<'a, Message> {
    let p = s.palette;
    let rail_id: &'static str = "rail_chapters";
    let scroll_x = s.rail_offsets.get(rail_id).copied().unwrap_or(0.0);
    let strip_w = item.chapters.len() as f32 * 188.0;
    let vis_w = (s.window_size.width - 112.0).min(DETAIL_MAX_WIDTH - 48.0).max(320.0);
    let max_scroll = s
        .rail_max_extents
        .get(rail_id)
        .copied()
        .unwrap_or((strip_w - vis_w).max(0.0));
    let step_dx = (vis_w * 0.78).clamp(360.0, 960.0);

    let header = row![
        icon(Icon::History, 18.0, p.accent),
        text("章节速跳").size(18).font(FONT_DISPLAY).color(p.text_primary),
        text(format!("{} 个章节", item.chapters.len()))
            .size(12)
            .font(FONT_MONO)
            .color(p.text_muted),
        Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut strip = row![].spacing(10);
    for (idx, ch) in item.chapters.iter().enumerate() {
        let label = if ch.name.trim().is_empty() {
            format!("章节 {}", idx + 1)
        } else {
            ch.name.clone()
        };
        let chip = button(
            row![
                container(
                    text(format_ms(ch.start_position_ms))
                        .size(10.5)
                        .font(FONT_MONO)
                        .color(p.accent_light),
                )
                .padding([2, 6])
                .style(move |_| badge_style(p.accent_soft, Color::TRANSPARENT, 6.0)),
                text(truncate_for_width(&label, 140.0, 12.0))
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(p.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press(Message::DetailPlayAt {
            item: item.clone(),
            start_ms: ch.start_position_ms,
        })
        .style(pill_button_style(p, false, RADIUS_CAPSULE))
        .padding([8, 14]);
        strip = strip.push(chip);
    }

    let scroller = scrollable(OverscrollTranslate::horizontal(
        s.motion.rail_overscroll(rail_id),
        container(strip).padding([4, 6]),
    ))
        .id(Id::new(rail_id))
        .on_scroll(move |vp| Message::RailScrolled {
            rail_id,
            x: vp.absolute_offset().x,
            max_x: (vp.content_bounds().width - vp.bounds().width).max(0.0),
        })
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ));

    let rail = floating_rail_chrome(
        rail_id,
        scroller.into(),
        scroll_x,
        max_scroll,
        44.0,
        22.0,
        36.0,
        step_dx,
        s.motion.rail_overscroll(rail_id),
        s.motion.rail_hover_t(rail_id),
        s.shift_held,
        p,
    );

    container(column![header, rail].spacing(14))
        .padding(22)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_STAGE))
        .into()
}

fn build_cast_section<'a>(s: &ViewState<'a>, item: &'a MediaItem) -> Element<'a, Message> {
    let p = s.palette;
    let rail_id: &'static str = "rail_cast";
    let scroll_x = s.rail_offsets.get(rail_id).copied().unwrap_or(0.0);
    let people: Vec<_> = item.people.iter().take(24).collect();
    let card_w = 124.0_f32;
    let rail_h = card_w + 68.0;
    let strip_w = people.len() as f32 * (card_w + 22.0);
    let vis_w = (s.window_size.width - 112.0).min(DETAIL_MAX_WIDTH - 48.0).max(320.0);
    let max_scroll = s
        .rail_max_extents
        .get(rail_id)
        .copied()
        .unwrap_or((strip_w - vis_w).max(0.0));
    let step_dx = (vis_w * 0.78).clamp(360.0, 960.0);

    let header = row![
        icon(Icon::People, 18.0, p.accent),
        text("演职员阵容").size(18).font(FONT_DISPLAY).color(p.text_primary),
        text(format!("{} 人", people.len()))
            .size(12)
            .font(FONT_MONO)
            .color(p.text_muted),
        Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut strip = row![].spacing(14);
    for person in people {
        let portrait: Element<'a, Message> = if let Some(u) = &person.image_uri {
            if let Some(h) = s.images.get(&cache_key_for_url(u)) {
                image(h.clone())
                    .width(Length::Fixed(card_w))
                    .height(Length::Fixed(card_w))
                    .content_fit(ContentFit::Cover)
                    .border_radius(RADIUS_CARD - 2.0)
                    .into()
            } else {
                placeholder_box(card_w, card_w, &person.name, p)
            }
        } else {
            placeholder_box(card_w, card_w, &person.name, p)
        };

        let role_label = person
            .role
            .as_deref()
            .filter(|r| !r.trim().is_empty())
            .unwrap_or_else(|| localized_person_kind(&person.kind));
        let as_item = MediaItem {
            id: person.id.clone(),
            name: person.name.clone(),
            kind: MediaItemKind::Person,
            image_uri: person.image_uri.clone(),
            ..Default::default()
        };

        let follow_t = s.motion.card_follow_t(&person.id);
        let card = button(
            column![
                container(portrait).style(move |_| iced::widget::container::Style {
                    border: Border {
                        color: p.tonal_border,
                        width: 1.0,
                        radius: (RADIUS_CARD - 2.0).into(),
                    },
                    ..Default::default()
                }),
                container(
                    text(truncate_for_width(&person.name, card_w - 2.0, 12.5))
                        .size(12.5)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(p.text_primary),
                )
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(18.0))
                .align_y(Alignment::Center)
                .clip(true),
                container(
                    text(truncate_for_width(role_label, card_w - 2.0, 11.0))
                        .size(11)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(p.text_muted),
                )
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(15.0))
                .align_y(Alignment::Center)
                .clip(true),
            ]
            .spacing(6),
        )
        .on_press(Message::OpenPersonWorks(as_item))
        .padding(4)
        .style(move |_, _status| {
            // Trailing hover progress: the fill glides in behind the scale instead of snapping.
            let t = follow_t.clamp(0.0, 1.0);
            button::Style {
                background: Some(Background::Color(Color {
                    a: p.tonal_surface_elevated.a * t,
                    ..p.tonal_surface_elevated
                })),
                border: Border {
                    color: Color { a: 0.55 * t, ..p.accent },
                    width: 1.0,
                    radius: RADIUS_CARD.into(),
                },
                ..Default::default()
            }
        });

        let p_hover_t = s.motion.card_hover_t(&person.id);
        let p_press_t = s.motion.card_press_t(&person.id);
        let p_scale = 1.0 + 0.045 * p_hover_t - 0.08 * p_press_t;
        let p_enter_id = person.id.clone();
        let card_el = mouse_area(PeekHoverCard::new(p_scale, person.id.clone(), card))
            .on_enter(Message::CardHovered(Some(p_enter_id)))
            .on_exit(Message::CardHovered(None));
        strip = strip.push(card_el);
    }

    let scroller = scrollable(OverscrollTranslate::horizontal(
        s.motion.rail_overscroll(rail_id),
        container(strip).padding(Padding {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        }),
    ))
    .id(Id::new(rail_id))
    .on_scroll(move |vp| Message::RailScrolled {
        rail_id,
        x: vp.absolute_offset().x,
        max_x: (vp.content_bounds().width - vp.bounds().width).max(0.0),
    })
    .direction(scrollable::Direction::Horizontal(
        scrollable::Scrollbar::new().width(0).scroller_width(0),
    ));

    let rail = floating_rail_chrome(
        rail_id,
        scroller.into(),
        scroll_x,
        max_scroll,
        rail_h,
        12.0 + card_w * 0.5,
        42.0,
        step_dx,
        s.motion.rail_overscroll(rail_id),
        s.motion.rail_hover_t(rail_id),
        s.shift_held,
        p,
    );

    container(column![header, rail].spacing(14))
        .padding(24)
        .width(Length::Fill)
        .style(move |_| panel_style(p, RADIUS_STAGE))
        .into()
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn summarize_streams(streams: &[MediaStream], kind: &str) -> Option<String> {
    let matches: Vec<&MediaStream> = streams.iter().filter(|s| s.kind.eq_ignore_ascii_case(kind)).collect();
    if matches.is_empty() {
        return None;
    }
    let first = matches[0];
    let mut parts = Vec::new();
    if let Some(lang) = first.language.as_deref().filter(|l| !l.trim().is_empty()) {
        parts.push(lang.to_ascii_uppercase());
    }
    if let Some(codec) = first.codec.as_deref().filter(|c| !c.trim().is_empty()) {
        parts.push(codec.to_ascii_uppercase());
    }
    let unit = if kind.eq_ignore_ascii_case("Audio") {
        "轨"
    } else {
        "条"
    };
    if parts.is_empty() {
        Some(format!("{} {unit}", matches.len()))
    } else {
        Some(format!("{} {unit} · {}", matches.len(), parts.join(" ")))
    }
}

fn localized_person_kind(kind: &str) -> &'static str {
    match kind.to_ascii_lowercase().as_str() {
        "director" => "导演",
        "writer" => "编剧",
        "producer" => "制片",
        "composer" => "配乐",
        "gueststar" => "客串",
        _ => "演员",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{shell, tests::test_renderer};
    use iced::advanced::{layout::Limits, widget::Tree, Layout};
    use peek_domain::{AppThemePreset, MediaChapter, MediaPerson};

    #[test]
    fn flight_lands_on_the_laid_out_poster_at_each_window_width() {
        let renderer = test_renderer();
        for width in [680.0, 720.0, 880.0, 1280.0, 1304.0, 1536.5, 1920.0] {
            let hero = DetailHeroLayout::for_width(width);
            let art = poster_image(
                Handle::from_rgba(1, 1, vec![255; 4]),
                Size::new(hero.poster_w, hero.poster_h),
                RADIUS_CARD,
            );
            let stage = stage_row(hero, art, Space::new().width(Length::Fill).into());
            let mut page = shell::content_frame(stage, DETAIL_MAX_WIDTH, width, 44.0);
            let mut tree = Tree::new(page.as_widget());
            let node = page.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(width, f32::INFINITY)),
            );
            let frame = Layout::new(&node).children().next().unwrap();
            let padded = frame.children().next().unwrap();
            let stack_or_row = padded.children().next().unwrap();
            let art_bounds = stack_or_row.children().next().unwrap().bounds();
            let dest = poster_rect(width, 0.0);
            assert_eq!((dest.w, dest.h), (art_bounds.width, art_bounds.height), "width={width}");
            assert_eq!((dest.x, dest.y), (art_bounds.x, art_bounds.y), "width={width}");
            assert_eq!(poster_rect(width, 120.0).y, art_bounds.y - 120.0);
        }
    }

    #[test]
    fn format_bytes_and_stream_summaries_work() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(42 * 1024 * 1024), "42 MB");
        assert_eq!(format_bytes((2.5 * 1024.0 * 1024.0 * 1024.0) as u64), "2.50 GB");

        let streams = vec![
            MediaStream {
                index: 1,
                kind: "Audio".into(),
                codec: Some("flac".into()),
                language: Some("jpn".into()),
                ..Default::default()
            },
            MediaStream {
                index: 2,
                kind: "Audio".into(),
                codec: Some("aac".into()),
                language: Some("eng".into()),
                ..Default::default()
            },
            MediaStream {
                index: 3,
                kind: "Subtitle".into(),
                codec: Some("ass".into()),
                language: Some("chi".into()),
                ..Default::default()
            },
        ];
        assert_eq!(summarize_streams(&streams, "Audio").as_deref(), Some("2 轨 · JPN FLAC"));
        assert_eq!(summarize_streams(&streams, "Subtitle").as_deref(), Some("1 条 · CHI ASS"));
        assert_eq!(summarize_streams(&streams, "Attachment"), None);
    }

    #[test]
    fn rich_detail_page_lays_out_at_wide_and_narrow_widths() {
        let renderer = test_renderer();
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let motion = crate::motion::MotionState::new([0.5, 0.6, 0.5], [0.8, 0.7, 0.6]);
        let item = MediaItem {
            id: "d-1".into(),
            name: "Cinema Test Film".into(),
            kind: MediaItemKind::Movie,
            tagline: Some("Beyond the horizon".into()),
            overview: Some("A very long overview text. ".repeat(18)),
            production_year: Some(2026),
            run_time_ms: Some(7_200_000),
            resume_position_ms: 1_800_000,
            community_rating: Some(8.7),
            official_rating: Some("PG-13".into()),
            genres: vec!["科幻".into(), "冒险".into()],
            tags: vec!["IMAX".into(), "Space".into()],
            chapters: vec![
                MediaChapter { name: "Opening".into(), start_position_ms: 0 },
                MediaChapter { name: "Act II".into(), start_position_ms: 2_400_000 },
            ],
            people: vec![MediaPerson {
                id: "p-1".into(),
                name: "Jane Doe".into(),
                kind: "Actor".into(),
                role: Some("Captain".into()),
                image_uri: None,
            }],
            media_sources: vec![
                MediaSourceInfo {
                    id: "src-1".into(),
                    name: "4K Remux".into(),
                    container: Some("mkv".into()),
                    width: Some(3840),
                    height: Some(2160),
                    video_codec: Some("hevc".into()),
                    video_range: Some("HDR10".into()),
                    file_size: Some(42_000_000_000),
                    ..Default::default()
                },
                MediaSourceInfo {
                    id: "src-2".into(),
                    name: "1080p Web".into(),
                    container: Some("mp4".into()),
                    width: Some(1920),
                    height: Some(1080),
                    video_codec: Some("h264".into()),
                    file_size: Some(4_500_000_000),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let empty_images = std::collections::HashMap::new();
        let empty_set = std::collections::HashSet::new();
        let empty_rails = std::collections::HashMap::new();
        let backend = crate::gpu_backend::BackendChoice {
            backend: "vulkan".into(),
            adapter_name: "Test".into(),
            fallback_used: false,
            reason: "test".into(),
        };
        let settings = peek_domain::PlaybackSettings::default();
        let frame = peek_mpv::FrameSnapshot::default();
        let page_enum = crate::messages::Page::Detail;
        let local_draft = crate::local_library::LibraryDraft::default();
        let default_update = crate::updater::UpdateState::new(crate::updater::InstallKind::Portable);

        for width in [1280.0, 720.0] {
            let s = ViewState {
                palette,
                rounded_window: false,
                window_size: Size::new(width, 800.0),
                compact_dock: false,
                page: &page_enum,
                session: None,
                saved_servers: &[],
                settings: &settings,
                settings_section: crate::messages::SettingsSection::default(),
                settings_storage_advanced: false,
                settings_updates_advanced: false,
                backend: &backend,
                cache_count: 0,
                toast: None,
                search_dropdown_open: false,
                shortcuts_modal_open: false,
                context_menu: None,
                confirm_remove_local: None,
                qc_modal_open: false,
                qc_code: None,
                qc_status: "",
                qc_busy: false,
                server_url_input: "",
                discovered: None,
                username_input: "",
                password_input: "",
                auth_error: None,
                auth_busy: false,
                home_loading: false,
                daily: &crate::recommendations::DailyPicks::default(),
                resume_items: &[],
                home_shelves: &[],
                library_views: &[],
                lib_parent_id: None,
                lib_path: &[],
                lib_sort: peek_domain::MediaLibrarySort::SortName,
                lib_kind: peek_domain::MediaLibraryKindFilter::All,
                lib_status: peek_domain::MediaLibraryStatusFilter::All,
                lib_bulk_mode: false,
                lib_selected: &empty_set,
                lib_year: "",
                lib_search: "",
                lib_items: &[],
                lib_total: 0,
                lib_loading: false,
                lib_sort_menu_open: false,
                lib_filter_dialog_open: false,
                lib_filter_draft_kind: peek_domain::MediaLibraryKindFilter::All,
                lib_filter_draft_status: peek_domain::MediaLibraryStatusFilter::All,
                lib_filter_draft_year: "",
                lib_filter_draft_search: "",
                lib_filter_year_error: None,
                search_input: "",
                search_history: &[],
                search_results: &[],
                search_loading: false,
                favorites: &[],
                favorites_loading: false,
                has_undo_unfav: false,
                actors: &[],
                actors_total: 0,
                actors_loading: false,
                person_works: &[],
                detail_item: Some(&item),
                detail_seasons: &[],
                detail_episodes: &[],
                detail_similar: &[],
                detail_selected_season: None,
                detail_selected_source: Some("src-1"),
                detail_overview_expanded: false,
                detail_loading: false,
                local_libraries: &[],
                local_draft: &local_draft,
                local_active_root: None,
                local_current_dir: None,
                local_entries: &[],
                local_error: None,
                local_strm_preview: None,
                images: &empty_images,
                active_title: None,
                active_item_id: None,
                player_paused: false,
                player_pos_ms: 0,
                player_dur_ms: 0,
                player_seek_preview_ms: None,
                player_volume: 85.0,
                player_muted: false,
                player_speed: 1.0,
                player_show_diag: false,
                player_diag_text: "",
                player_tracks: &[],
                player_chapters: &[],
                player_hover_ms: None,
                player_buffered_ms: 0,
                player_method: None,
                player_popover: crate::messages::PlayerPopover::None,
                player_fullscreen: false,
                player_hud_t: 1.0,
                player_hud_slide: 0.0,
                player_loading_stage: None,
                player_error: None,
                player_episodes: &[],
                video_frame: &frame,
                theme_preset: AppThemePreset::MorandiLightSage,
                motion: &motion,
                current_scroll_y: 0.0,
                hero_index: 0,
                poster_accent: None,
                rail_offsets: &empty_rails,
                rail_max_extents: &empty_rails,
                shift_held: false,
                update: &default_update,
            };
            let mut el = build_detail_page(&s);
            let mut tree = Tree::new(el.as_widget());
            let node = el.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(width, f32::INFINITY)),
            );
            assert!(node.size().height > 500.0);
        }
    }
}
