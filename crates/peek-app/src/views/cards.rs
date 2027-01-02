//! Poster cards (gallery hover lift, frosted bottom-right quick-play, strict single-line titles,
//! deterministic Morandi gradient placeholders), dual-side dynamic rail feathering, and
//! breathing Morandi skeleton loaders.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use iced::advanced::layout::Layout;
use iced::gradient::Linear;
use iced::widget::image::Handle;
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, slider, stack, text, tooltip,
    Id, Space,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Radians, Rectangle,
    Shadow, Vector,
};
use peek_domain::{
    MediaItem, MediaItemKind, CARD_WIDTH_MAX, CARD_WIDTH_MIN,
};

use crate::anchor_card::AnchorCard;
use crate::icons::{icon, Icon};
use crate::image_cache::cache_key_for_url;
use crate::messages::Message;
use crate::motion::{MotionState, PosterSource};
use crate::theme::{
    badge_style, pill_button_style, poster_button_style, slider_style, smoked_panel_style,
    stage_panel_style, PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_CARD,
    RADIUS_INPUT,
};
use crate::views::truncate_for_width;
use crate::widgets::controls::RealGlassPillProgram;
use crate::widgets::hover_card::PeekHoverCard;
use crate::widgets::card_reveal::{CardReveal, RevealBook};
use crate::widgets::smooth_scroll::{OverscrollTranslate, SmoothScrollArea};
use iced::widget::shader::Shader;

pub(super) const ARTWORK_RADIUS: f32 = RADIUS_CARD - 3.0;

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub(crate) fn rail_slot_pair(rail_id: &str) -> u8 {
    let idx = match rail_id {
        "rail_resume" | "rail_episodes" => 0,
        "rail_shelf_0" | "rail_chapters" => 1,
        "rail_shelf_1" | "rail_cast" => 2,
        "rail_shelf_2" | "rail_similar" => 0,
        "rail_shelf_3" => 1,
        "rail_shelf_4" => 2,
        _ => 0,
    };
    idx
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn floating_rail_chrome<'a>(
    rail_id: &'static str,
    scroller: Element<'a, Message>,
    scroll_x: f32,
    max_scroll: f32,
    rail_h: f32,
    btn_center_y: f32,
    btn_size: f32,
    step_dx: f32,
    overscroll_x: f32,
    hover_alpha: f32,
    shift_held: bool,
    p: PeekPalette,
) -> Element<'a, Message> {
    let overflows = max_scroll > 4.0;
    let can_back = scroll_x > 2.0;
    let can_fwd = overflows && scroll_x < (max_scroll - 2.0).max(0.0);
    let left_fade_a = (scroll_x / 32.0).clamp(0.0, 1.0);
    let right_fade_a = if overflows {
        ((max_scroll - scroll_x) / 32.0).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let smooth = SmoothScrollArea::horizontal(rail_id, 0.0, true, shift_held, scroller);
    let _ = overscroll_x;
    let mut layers = stack![smooth];
    let [sr, sg, sb] = p.scrim_rgb;
    if left_fade_a > 0.02 {
        let a = left_fade_a * 0.58;
        let left_fade = container(Space::new().width(Length::Fixed(54.0)).height(Length::Fixed(rail_h)))
            .width(Length::Fixed(54.0))
            .height(Length::Fixed(rail_h))
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Gradient(
                    Linear::new(Radians(std::f32::consts::FRAC_PI_2))
                        .add_stop(0.0, Color::from_rgba(sr, sg, sb, a))
                        .add_stop(0.45, Color::from_rgba(sr, sg, sb, a * 0.42))
                        .add_stop(1.0, Color::TRANSPARENT)
                        .into(),
                )),
                ..Default::default()
            });
        layers = layers.push(
            container(left_fade)
                .width(Length::Fill)
                .align_x(Alignment::Start),
        );
    }
    if right_fade_a > 0.02 {
        let a = right_fade_a * 0.58;
        let right_fade = container(Space::new().width(Length::Fixed(54.0)).height(Length::Fixed(rail_h)))
            .width(Length::Fixed(54.0))
            .height(Length::Fixed(rail_h))
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Gradient(
                    Linear::new(Radians(std::f32::consts::FRAC_PI_2))
                        .add_stop(0.0, Color::TRANSPARENT)
                        .add_stop(0.55, Color::from_rgba(sr, sg, sb, a * 0.42))
                        .add_stop(1.0, Color::from_rgba(sr, sg, sb, a))
                        .into(),
                )),
                ..Default::default()
            });
        layers = layers.push(
            container(right_fade)
                .width(Length::Fill)
                .align_x(Alignment::End),
        );
    }

    let slot_base = 6 + rail_slot_pair(rail_id) * 2;
    let btn_top = (btn_center_y - btn_size * 0.5).max(2.0);
    if can_back && hover_alpha > 0.02 {
        let btn = floating_glass_rail_btn(
            slot_base,
            Icon::ChevronLeft,
            "向前浏览",
            Message::RailScroll {
                rail_id,
                delta_x: -step_dx,
            },
            btn_size,
            hover_alpha,
            p,
        );
        layers = layers.push(
            container(btn)
                .width(Length::Fill)
                .align_x(Alignment::Start)
                .padding(Padding {
                    top: btn_top,
                    right: 0.0,
                    bottom: 0.0,
                    left: 8.0,
                }),
        );
    }
    if can_fwd && hover_alpha > 0.02 {
        let btn = floating_glass_rail_btn(
            slot_base + 1,
            Icon::ChevronRight,
            "向后浏览",
            Message::RailScroll {
                rail_id,
                delta_x: step_dx,
            },
            btn_size,
            hover_alpha,
            p,
        );
        layers = layers.push(
            container(btn)
                .width(Length::Fill)
                .align_x(Alignment::End)
                .padding(Padding {
                    top: btn_top,
                    right: 8.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
        );
    }

    mouse_area(layers)
        .on_enter(Message::RailHovered(Some(rail_id)))
        .on_exit(Message::RailHovered(None))
        .into()
}

fn floating_glass_rail_btn<'a>(
    slot: u8,
    glyph: Icon,
    label: &'a str,
    on_press: Message,
    size: f32,
    alpha: f32,
    p: PeekPalette,
) -> Element<'a, Message> {
    let icon_sz = if size >= 40.0 { 18.0 } else { 15.5 };
    let glass = Shader::new(RealGlassPillProgram {
        slot,
        radius: size * 0.5,
        bevel: 10.0,
        refract: 10.5,
        dispersion: 0.12,
        opacity: alpha.clamp(0.0, 1.0),
        is_light: p.is_light,
        accent: [p.accent.r, p.accent.g, p.accent.b, 0.40],
        base_tint: [p.glass_tint.r, p.glass_tint.g, p.glass_tint.b, 0.26],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let fg = Color {
        a: alpha.clamp(0.0, 1.0),
        ..p.text_primary
    };
    let hit = button(
        container(icon(glyph, icon_sz, fg))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(on_press)
    .padding(0)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if hovered {
            if p.is_light {
                Color::from_rgba(1.0, 1.0, 1.0, 0.24 * alpha)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.14 * alpha)
            }
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if hovered {
                Color {
                    a: alpha.clamp(0.0, 1.0),
                    ..p.accent_light
                }
            } else {
                fg
            },
            border: Border {
                radius: (size * 0.5).into(),
                ..Default::default()
            },
            ..Default::default()
        }
    });

    let pill = container(stack![glass, hit])
        .width(Length::Fixed(size))
        .height(Length::Fixed(size));

    tooltip(
        pill,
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

#[allow(clippy::too_many_arguments)]
pub fn section_rail<'a>(
    rail_id: &'static str,
    title: &'a str,
    items: &'a [MediaItem],
    images: &'a HashMap<String, Handle>,
    motion: &'a MotionState,
    hidden_card_id: Option<&'a str>,
    p: PeekPalette,
    viewport_w: f32,
    card_w: f32,
    scroll_x: f32,
    reported_max_scroll: Option<f32>,
    shift_held: bool,
) -> Element<'a, Message> {
    let poster_h = (card_w / 0.62).round();
    let rail_h = poster_h + 74.0;
    let strip_w = items.len() as f32 * (card_w + 10.0 + 14.0);
    let vis_w = crate::views::shell::browse_avail_width(viewport_w);
    let max_scroll = reported_max_scroll.unwrap_or((strip_w - vis_w).max(0.0));
    let step_dx = (vis_w * 0.78).clamp(360.0, 960.0);

    let mut strip = row![].spacing(14);
    for item in items {
    strip = strip.push(poster_card_with_motion(
        item,
        images,
        motion.hovered_card.as_deref(),
        motion.card_hover_t(&item.id),
        motion.card_follow_t(&item.id),
        motion.card_press_t(&item.id),
        hidden_card_id,
        PosterSource::Rail(rail_id),
        p,
        card_w,
        false,
        false,
        Some((&motion.reveals, format!("{}/{rail_id}/{}", motion.reveal_scope, item.id))),
    ));
    }

    let header = row![
        text(title).size(18).font(FONT_DISPLAY).color(p.text_primary),
        text(format!("{}", items.len()))
            .size(12)
            .font(FONT_MONO)
            .color(p.text_muted),
        Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let scroller = scrollable(OverscrollTranslate::horizontal(
        motion.rail_overscroll(rail_id),
        container(strip).padding(Padding {
            top: 10.0,
            right: 8.0,
            bottom: 10.0,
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
        15.0 + poster_h * 0.5,
        42.0,
        step_dx,
        motion.rail_overscroll(rail_id),
        motion.rail_hover_t(rail_id),
        shift_held,
        p,
    );

    column![header, rail].spacing(10).into()
}

pub const CARD_BUTTON_PAD: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLayout {
    pub cols: usize,
    pub card_w: f32,
    pub gap_x: f32,
    pub gap_y: f32,
}

impl GridLayout {
    pub fn compute(avail_w: f32, target_card_w: f32) -> Self {
        let avail = avail_w.max(240.0);
        let target = target_card_w.clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
        let gap_x = (target * 0.095).round().clamp(12.0, 22.0);
        let gap_y = (gap_x + 4.0).clamp(14.0, 26.0);
        let target_outer = target + CARD_BUTTON_PAD * 2.0;
        let min_cols = if avail < 360.0 { 1.0 } else { 2.0 };
        let max_cols = ((avail + gap_x)
            / (CARD_WIDTH_MIN * 0.85 + CARD_BUTTON_PAD * 2.0 + gap_x))
            .floor()
            .max(min_cols);
        let cols = ((avail + gap_x) / (target_outer + gap_x))
            .round()
            .clamp(min_cols, max_cols) as usize;
        let outer_w = ((avail - gap_x * cols.saturating_sub(1) as f32) / cols as f32)
            .floor()
            .max(90.0);
        let card_w = (outer_w - CARD_BUTTON_PAD * 2.0).max(80.0);
        Self {
            cols,
            card_w,
            gap_x,
            gap_y,
        }
    }

    pub fn outer_card_w(&self) -> f32 {
        self.card_w + CARD_BUTTON_PAD * 2.0
    }

    pub fn row_width(&self) -> f32 {
        self.cols as f32 * self.outer_card_w()
            + self.cols.saturating_sub(1) as f32 * self.gap_x
    }
}

pub fn step_card_width(avail_w: f32, current_target: f32, dir: i8) -> f32 {
    let cur = GridLayout::compute(avail_w, current_target);
    let desired_cols = if dir > 0 {
        cur.cols.saturating_sub(1).max(2)
    } else if dir < 0 {
        cur.cols + 1
    } else {
        return current_target.clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
    };
    let avail = avail_w.max(240.0);
    let next_outer =
        (avail - cur.gap_x * desired_cols.saturating_sub(1) as f32) / desired_cols as f32;
    (next_outer - CARD_BUTTON_PAD * 2.0)
        .round()
        .clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX)
}

pub fn card_size_control<'a>(
    avail_w: f32,
    target_card_w: f32,
    compact: bool,
    p: PeekPalette,
) -> Element<'a, Message> {
    let clamped = target_card_w.clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
    let layout = GridLayout::compute(avail_w, clamped);
    let can_shrink = clamped > CARD_WIDTH_MIN + 0.5;
    let can_grow = clamped < CARD_WIDTH_MAX - 0.5;

    let minus_btn = button(text("−").size(13).font(FONT_MONO))
        .on_press_maybe(can_shrink.then_some(Message::StepCardWidth(-1)))
        .style(pill_button_style(p, false, RADIUS_BADGE))
        .padding([3, 7]);
    let plus_btn = button(text("+").size(13).font(FONT_MONO))
        .on_press_maybe(can_grow.then_some(Message::StepCardWidth(1)))
        .style(pill_button_style(p, false, RADIUS_BADGE))
        .padding([3, 7]);

    let size_slider = slider(CARD_WIDTH_MIN..=CARD_WIDTH_MAX, clamped, Message::SetCardWidth)
        .step(2.0_f32)
        .on_release(Message::CommitCardWidth)
        .width(Length::Fixed(if compact { 84.0 } else { 108.0 }))
        .style(slider_style(p));

    let label = if compact {
        format!("{}列", layout.cols)
    } else {
        format!("{}列 · {}px", layout.cols, layout.card_w.round() as u32)
    };
    let readout_btn = button(text(label).size(11).font(FONT_MONO))
        .on_press(Message::ResetCardWidth)
        .style(pill_button_style(p, false, RADIUS_BADGE))
        .padding([4, 8]);
    let readout_tip = tooltip(
        readout_btn,
        container(
            text("点击重置为默认卡片尺寸 (Ctrl+0)")
                .size(12)
                .font(FONT_DISPLAY)
                .color(p.text_primary),
        )
        .padding([5, 10]),
        tooltip::Position::Bottom,
    )
    .gap(8)
    .padding(0)
    .delay(Duration::from_millis(120))
    .style(move |_| smoked_panel_style(p, 10.0));

    container(
        row![minus_btn, size_slider, plus_btn, readout_tip]
            .spacing(6)
            .align_y(Alignment::Center),
    )
    .padding(4)
    .style(move |_| iced::widget::container::Style {
        background: Some(Background::Color(p.tonal_surface)),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: RADIUS_INPUT.into(),
        },
        ..Default::default()
    })
    .into()
}

#[allow(clippy::too_many_arguments)]
pub fn poster_grid<'a>(
    items: &'a [MediaItem],
    images: &'a HashMap<String, Handle>,
    motion: &'a MotionState,
    hidden_card_id: Option<&'a str>,
    p: PeekPalette,
    avail_w: f32,
    target_card_w: f32,
    bulk_mode: bool,
    selected: &'a HashSet<String>,
) -> Element<'a, Message> {
    poster_grid_impl(
        items, images, motion, hidden_card_id, p, avail_w, target_card_w, bulk_mode, selected, false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn library_poster_grid<'a>(
    items: &'a [MediaItem],
    images: &'a HashMap<String, Handle>,
    motion: &'a MotionState,
    hidden_card_id: Option<&'a str>,
    p: PeekPalette,
    avail_w: f32,
    target_card_w: f32,
    bulk_mode: bool,
    selected: &'a HashSet<String>,
) -> Element<'a, Message> {
    poster_grid_impl(
        items, images, motion, hidden_card_id, p, avail_w, target_card_w, bulk_mode, selected, true,
    )
}

#[allow(clippy::too_many_arguments)]
fn poster_grid_impl<'a>(
    items: &'a [MediaItem],
    images: &'a HashMap<String, Handle>,
    motion: &'a MotionState,
    hidden_card_id: Option<&'a str>,
    p: PeekPalette,
    avail_w: f32,
    target_card_w: f32,
    bulk_mode: bool,
    selected: &'a HashSet<String>,
    curved: bool,
) -> Element<'a, Message> {
    let layout = GridLayout::compute(avail_w, target_card_w);
    let curve = crate::widgets::library_curve::Viewport::default();
    let mut rows = column![]
        .spacing(layout.gap_y)
        .width(Length::Fixed(layout.row_width()));
    for chunk in items.chunks(layout.cols) {
        let mut r = row![].spacing(layout.gap_x);
        for item in chunk {
            r = r.push(poster_card_with_motion(
                item,
                images,
                motion.hovered_card.as_deref(),
                motion.card_hover_t(&item.id),
                motion.card_follow_t(&item.id),
                motion.card_press_t(&item.id),
                hidden_card_id,
                PosterSource::Grid,
                p,
                layout.card_w,
                bulk_mode,
                selected.contains(&item.id),
                Some((&motion.reveals, format!("{}/grid/{}", motion.reveal_scope, item.id))),
            ));
        }
        rows = if curved {
            rows.push(curve.row(layout.gap_x, r))
        } else {
            rows.push(r)
        };
    }
    let content = container(rows).center_x(Length::Fill);
    if curved {
        curve.grid(content)
    } else {
        content.into()
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn poster_card<'a>(
    item: &'a MediaItem,
    images: &'a HashMap<String, Handle>,
    hovered_id: Option<&'a str>,
    hidden_card_id: Option<&'a str>,
    source: PosterSource,
    p: PeekPalette,
    card_w: f32,
    bulk_mode: bool,
    is_selected: bool,
) -> Element<'a, Message> {
    let hover_t = if hovered_id == Some(item.id.as_str()) {
        1.0
    } else {
        0.0
    };
    poster_card_with_motion(
        item,
        images,
        hovered_id,
        hover_t,
        hover_t,
        0.0,
        hidden_card_id,
        source,
        p,
        card_w,
        bulk_mode,
        is_selected,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn poster_card_with_motion<'a>(
    item: &'a MediaItem,
    images: &'a HashMap<String, Handle>,
    hovered_id: Option<&'a str>,
    hover_t_raw: f32,
    follow_t_raw: f32,
    press_t_raw: f32,
    hidden_card_id: Option<&'a str>,
    source: PosterSource,
    p: PeekPalette,
    card_w: f32,
    bulk_mode: bool,
    is_selected: bool,
    reveal: Option<(&RevealBook, String)>,
) -> Element<'a, Message> {
    let poster_h = if item.kind == MediaItemKind::Person {
        card_w
    } else {
        (card_w / 0.62).round()
    };
    let is_hidden = hidden_card_id == Some(item.id.as_str());
    let hover_t = if is_hidden {
        0.0
    } else if hover_t_raw > 0.001 {
        hover_t_raw.clamp(0.0, 1.0)
    } else if hovered_id == Some(item.id.as_str()) {
        0.0
    } else {
        0.0
    };
    // Shadow / stroke / title / quick-play trail the scale (layered follow-through).
    let follow_t = if is_hidden {
        0.0
    } else {
        follow_t_raw.clamp(0.0, 1.0)
    };
    let press_t = if is_hidden {
        0.0
    } else {
        press_t_raw.clamp(0.0, 1.0)
    };
    let is_hovered = hover_t > 0.04;
    let card_scale = if is_hidden {
        1.0
    } else {
        1.0 + 0.045 * hover_t - 0.08 * press_t
    };

    let thumb: Element<'a, Message> = if is_hidden {
        Space::new()
            .width(Length::Fixed(card_w))
            .height(Length::Fixed(poster_h))
            .into()
    } else if let Some(uri) = &item.image_uri {
        let key = cache_key_for_url(uri);
        if let Some(handle) = images.get(&key) {
            let artwork = image(handle.clone())
                .width(Length::Fixed(card_w))
                .height(Length::Fixed(poster_h))
                .content_fit(ContentFit::Cover)
                .border_radius(ARTWORK_RADIUS);
            if let Some((book, scope)) = &reveal {
                stack![placeholder_box(card_w, poster_h, &item.name, p),
                    CardReveal::new(book, format!("cover/{scope}/{key}"), artwork).cover()].into()
            } else { artwork.into() }
        } else {
            placeholder_box(card_w, poster_h, &item.name, p)
        }
    } else {
        placeholder_box(card_w, poster_h, &item.name, p)
    };

    let status_badge: Element<'a, Message> = if item.favorite {
        container(icon(Icon::HeartFilled, 12.0, p.favorite_rose))
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| badge_style(p.card_badge_bg, p.tonal_border, 12.0))
            .into()
    } else if item.played {
        container(icon(Icon::Check, 12.0, p.success))
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| badge_style(p.card_badge_bg, p.tonal_border, 12.0))
            .into()
    } else {
        Space::new().width(0).height(0).into()
    };

    let check_badge: Element<'a, Message> = if bulk_mode {
        container(if is_selected {
            icon(Icon::Check, 12.0, p.on_accent)
        } else {
            icon(Icon::Check, 12.0, Color::TRANSPARENT)
        })
        .width(Length::Fixed(22.0))
        .height(Length::Fixed(22.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| {
            badge_style(
                if is_selected { p.accent } else { p.card_badge_bg },
                if is_selected { p.accent } else { p.outline },
                11.0,
            )
        })
        .into()
    } else {
        Space::new().width(0).height(0).into()
    };

    // Resume progress bar strip along bottom edge of poster
    let progress_overlay: Element<'a, Message> = if let Some(dur) = item.run_time_ms {
        if dur > 0 && item.resume_position_ms > 0 {
            let pct = (item.resume_position_ms as f32 / dur as f32).clamp(0.03, 1.0);
            let fill_w = (card_w - 12.0) * pct;
            container(
                container(Space::new().width(Length::Fixed(fill_w)).height(Length::Fixed(3.0)))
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
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.42))),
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

    let artwork_shadow = if follow_t > 0.02 && !is_hidden {
        Shadow {
            color: Color::from_rgba(
                0.10,
                0.11,
                0.13,
                follow_t * if p.is_light { 0.24 } else { 0.48 },
            ),
            offset: Vector::new(0.0, 10.0 * follow_t),
            blur_radius: 22.0 * follow_t,
        }
    } else {
        Shadow::default()
    };
    let artwork_border_color = if is_selected {
        p.accent
    } else if follow_t > 0.01 && !is_hidden {
        lerp_color(p.tonal_border, Color { a: 0.78, ..p.accent }, follow_t)
    } else {
        p.tonal_border
    };
    let artwork_border_w = if is_selected {
        2.0
    } else {
        1.0 + 0.6 * follow_t
    };

    let artwork = container(stack![
        container(thumb).style(move |_| iced::widget::container::Style {
            border: Border {
                color: artwork_border_color,
                width: artwork_border_w,
                radius: (RADIUS_CARD - 2.0).into(),
            },
            shadow: artwork_shadow,
            ..Default::default()
        }),
        container(status_badge)
            .width(Length::Fixed(card_w))
            .padding(7)
            .align_x(Alignment::End),
        container(check_badge)
            .width(Length::Fixed(card_w))
            .padding(7)
            .align_x(Alignment::Start),
        container(progress_overlay)
            .width(Length::Fixed(card_w))
            .height(Length::Fixed(poster_h))
            .padding([0, 6])
            .align_y(Alignment::End),
    ])
    .width(Length::Fixed(card_w))
    .height(Length::Fixed(poster_h));

    let subtitle = if let Some(year) = item.production_year {
        format!("{year} · {}", item.kind.label())
    } else {
        item.kind.label().to_string()
    };

    let on_press = if bulk_mode {
        Message::LibraryToggleSelect(item.id.clone())
    } else if item.kind == MediaItemKind::Person {
        Message::OpenPersonWorks(item.clone())
    } else {
        Message::OpenDetail(item.clone(), None)
    };

    let title_size = if card_w < 142.0 {
        12.5
    } else if card_w > 210.0 {
        14.0
    } else {
        13.0
    };
    let title_h = if card_w > 210.0 { 21.0 } else { 19.0 };
    let title_box = container(
        text(truncate_for_width(&item.name, card_w - 2.0, title_size))
            .size(title_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(if is_selected {
                p.accent_light
            } else {
                lerp_color(p.text_primary, p.accent_light, follow_t)
            }),
    )
    .width(Length::Fixed(card_w))
    .height(Length::Fixed(title_h))
    .align_y(Alignment::Center)
    .clip(true);

    let sub_row = row![
        text(subtitle).size(11).color(p.text_muted),
        Space::new().width(Length::Fill),
        if let Some(r) = item.community_rating {
            text(format!("★ {r:.1}"))
                .size(10)
                .font(FONT_MONO)
                .color(p.rating_gold)
        } else {
            text("").size(10)
        },
    ]
    .width(Length::Fixed(card_w))
    .height(Length::Fixed(16.0))
    .align_y(Alignment::Center);

    let body = column![artwork, title_box, sub_row].spacing(6);

    let btn = button(body)
        .on_press(on_press)
        .padding(5)
        .style(poster_button_style(p, if is_selected { 1.0 } else { follow_t }));

    let base_card = AnchorCard::new(btn, source, card_artwork_bounds);

    // Keep child 1 mounted unconditionally so widget tree topology stays constant across hover.
    let quick_play_layer: Element<'a, Message> =
        if is_hovered && !bulk_mode && item.kind != MediaItemKind::Person && !is_hidden {
            let qp_icon_col = Color {
                a: follow_t,
                ..if p.is_light { p.accent } else { p.accent_light }
            };
            let qp_btn = button(
                container(icon(Icon::Play, 14.0, qp_icon_col))
                    .width(Length::Fixed(36.0))
                    .height(Length::Fixed(36.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::TriggerPlayPlaceholder(item.clone()))
            .padding(0)
            .style(move |_, status| {
                let hov = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let bg = if hov {
                    Color { a: follow_t, ..p.accent }
                } else if p.is_light {
                    Color::from_rgba(0.98, 0.97, 0.95, 0.92 * follow_t)
                } else {
                    Color::from_rgba(0.14, 0.16, 0.20, 0.84 * follow_t)
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        color: if hov {
                            Color { a: follow_t, ..p.accent_light }
                        } else if p.is_light {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.90 * follow_t)
                        } else {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.24 * follow_t)
                        },
                        width: 1.0,
                        radius: 18.0.into(),
                    },
                    shadow: Shadow {
                        color: Color::from_rgba(
                            0.08,
                            0.09,
                            0.11,
                            follow_t * if p.is_light { 0.22 } else { 0.42 },
                        ),
                        offset: Vector::new(0.0, 4.0 * follow_t),
                        blur_radius: 12.0 * follow_t,
                    },
                    text_color: if hov { p.on_accent } else { p.accent },
                    ..Default::default()
                }
            });
            container(qp_btn)
                .padding(Padding {
                    top: 5.0 + poster_h - 48.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 5.0 + card_w - 46.0,
                })
                .into()
        } else {
            Space::new().width(0).height(0).into()
        };

    let id_enter = item.id.clone();
    let item_ctx = item.clone();
    let inner = PeekHoverCard::new(card_scale, item.id.clone(), stack![base_card, quick_play_layer]);
    let card = mouse_area(inner)
        .on_enter(Message::CardHovered(Some(id_enter)))
        .on_exit(Message::CardHovered(None))
        .on_right_press(Message::OpenContextMenu(item_ctx));
    if let Some((book, key)) = reveal { CardReveal::new(book, key, card).into() }
    else { card.into() }
}

fn card_artwork_bounds(layout: Layout<'_>) -> Option<Rectangle> {
    layout
        .children()
        .next()
        .and_then(|c| c.children().next())
        .map(|a| a.bounds())
}

pub(crate) fn placeholder_palette_index(label: &str) -> usize {
    let mut hash: u32 = 2_166_136_261;
    for b in label.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    (hash as usize) % 6
}

pub fn placeholder_box<'a>(w: f32, h: f32, label: &'a str, p: PeekPalette) -> Element<'a, Message> {
    const LIGHT_PAIRS: [(u32, u32); 6] = [
        (0xCBD5CD, 0xDCE2DA),
        (0xC8D3DC, 0xDCE3E8),
        (0xDDD4C8, 0xEAE3D9),
        (0xDCCBC2, 0xEAE0D9),
        (0xDAC9CC, 0xE8DDE0),
        (0xCED0DC, 0xE0E2EA),
    ];
    const DARK_PAIRS: [(u32, u32); 6] = [
        (0x2A3532, 0x1E2528),
        (0x283340, 0x1D232C),
        (0x38312B, 0x25211E),
        (0x3A2D2B, 0x261F20),
        (0x352C36, 0x231E26),
        (0x29313B, 0x1E222A),
    ];
    let hex_color = |c: u32| {
        Color::from_rgb8(((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8)
    };
    let idx = placeholder_palette_index(label);
    let (c0, c1) = if p.is_light {
        LIGHT_PAIRS[idx]
    } else {
        DARK_PAIRS[idx]
    };
    let start_col = hex_color(c0);
    let end_col = hex_color(c1);

    let ch = label
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "·".into());

    let medallion = container(text(ch).size(22).font(FONT_DISPLAY).color(p.text_primary))
        .width(Length::Fixed(48.0))
        .height(Length::Fixed(48.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color::from_rgba(
                1.0,
                1.0,
                1.0,
                if p.is_light { 0.34 } else { 0.08 },
            ))),
            border: Border {
                color: Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if p.is_light { 0.56 } else { 0.14 },
                ),
                width: 1.0,
                radius: 24.0.into(),
            },
            ..Default::default()
        });

    let inner: Element<'a, Message> = if h >= 180.0 {
        column![
            medallion,
            text("NO COVER")
                .size(9.5)
                .font(FONT_MONO)
                .color(Color { a: 0.42, ..p.text_muted }),
        ]
        .spacing(10)
        .align_x(Alignment::Center)
        .into()
    } else {
        medallion.into()
    };

    container(inner)
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Gradient(
                Linear::new(Radians(0.72))
                    .add_stop(0.0, start_col)
                    .add_stop(1.0, end_col)
                    .into(),
            )),
            border: Border {
                color: p.tonal_border,
                width: 1.0,
                radius: ARTWORK_RADIUS.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn empty_state_medallion<'a>(ic: Icon, color: Color, p: PeekPalette) -> Element<'a, Message> {
    container(icon(ic, 24.0, color))
        .width(Length::Fixed(52.0))
        .height(Length::Fixed(52.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(Color::from_rgba(
                1.0,
                1.0,
                1.0,
                if p.is_light { 0.58 } else { 0.08 },
            ))),
            border: Border {
                color: p.tonal_border,
                width: 1.0,
                radius: 26.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn skeleton_tone(phase: f32, index: usize, p: PeekPalette) -> Color {
    let w = 0.5 + 0.5 * (phase - index as f32 * 0.42).sin();
    let alpha = 0.055 + 0.045 * w;
    if p.is_light {
        Color::from_rgba(0.18, 0.20, 0.22, alpha)
    } else {
        Color::from_rgba(0.96, 0.94, 0.92, alpha)
    }
}

fn skeleton_bar<'a>(w: Length, h: f32, radius: f32, tone: Color) -> Element<'a, Message> {
    container(Space::new().width(w).height(Length::Fixed(h)))
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(tone)),
            border: Border {
                radius: radius.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn skeleton_card<'a>(
    card_w: f32,
    poster_h: f32,
    index: usize,
    phase: f32,
    p: PeekPalette,
) -> Element<'a, Message> {
    let t0 = skeleton_tone(phase, index, p);
    let t1 = skeleton_tone(phase, index + 1, p);
    container(
        column![
            skeleton_bar(Length::Fixed(card_w), poster_h, ARTWORK_RADIUS, t0),
            skeleton_bar(Length::Fixed(card_w * 0.78), 12.0, 6.0, t1),
            skeleton_bar(Length::Fixed(card_w * 0.46), 10.0, 5.0, t1),
        ]
        .spacing(7),
    )
    .padding(5)
    .into()
}

pub fn skeleton_poster_grid<'a>(
    count: usize,
    avail_w: f32,
    target_card_w: f32,
    is_square: bool,
    phase: f32,
    p: PeekPalette,
) -> Element<'a, Message> {
    let layout = GridLayout::compute(avail_w, target_card_w);
    let poster_h = if is_square {
        layout.card_w
    } else {
        (layout.card_w / 0.62).round()
    };
    let indices: Vec<usize> = (0..count).collect();
    let mut rows = column![]
        .spacing(layout.gap_y)
        .width(Length::Fixed(layout.row_width()));
    for chunk in indices.chunks(layout.cols) {
        let mut r = row![].spacing(layout.gap_x);
        for &i in chunk {
            r = r.push(skeleton_card(layout.card_w, poster_h, i, phase, p));
        }
        rows = rows.push(r);
    }
    container(rows).center_x(Length::Fill).into()
}

pub fn skeleton_home_view<'a>(phase: f32, p: PeekPalette) -> Element<'a, Message> {
    let ambient = [p.accent.r, p.accent.g, p.accent.b];
    let t0 = skeleton_tone(phase, 0, p);
    let t1 = skeleton_tone(phase, 1, p);
    let t2 = skeleton_tone(phase, 2, p);

    let hero = container(
        row![
            column![
                row![
                    skeleton_bar(Length::Fixed(72.0), 22.0, 8.0, t0),
                    skeleton_bar(Length::Fixed(48.0), 22.0, 8.0, t1),
                    skeleton_bar(Length::Fixed(56.0), 22.0, 8.0, t1),
                ]
                .spacing(8),
                skeleton_bar(Length::Fixed(320.0), 34.0, 10.0, t0),
                skeleton_bar(Length::Fixed(420.0), 14.0, 7.0, t1),
                skeleton_bar(Length::Fixed(360.0), 14.0, 7.0, t2),
                Space::new().height(8),
                row![
                    skeleton_bar(Length::Fixed(118.0), 40.0, 20.0, t0),
                    skeleton_bar(Length::Fixed(96.0), 40.0, 20.0, t1),
                    skeleton_bar(Length::Fixed(86.0), 40.0, 20.0, t2),
                ]
                .spacing(12),
            ]
            .spacing(12)
            .width(Length::Fill),
            skeleton_bar(Length::Fixed(188.0), 282.0, RADIUS_CARD, t0),
        ]
        .spacing(32)
        .align_y(Alignment::Center)
        .padding([28, 32]),
    )
    .width(Length::Fill)
    .style(move |_| stage_panel_style(p, ambient));

    let mut col = column![hero].spacing(24);
    for r_idx in 0..2 {
        let mut strip = row![].spacing(14);
        for c_idx in 0..7 {
            strip = strip.push(skeleton_card(158.0, (158.0 / 0.62_f32).round(), r_idx * 3 + c_idx, phase, p));
        }
        col = col.push(
            column![
                skeleton_bar(Length::Fixed(132.0), 20.0, 8.0, skeleton_tone(phase, r_idx, p)),
                container(strip).clip(true),
            ]
            .spacing(12),
        );
    }
    col.into()
}
