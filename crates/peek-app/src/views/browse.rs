//! Browse views: Home (Hero Stage + horizontal rails), Library (sort/filter/density/bulk bar),
//! Search results, Favorites (undo + empty CTA), and Actors grid.

use iced::widget::image::Handle;
use iced::widget::{button, column, container, mouse_area, row, text, text_input, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use peek_domain::{
    MediaLibraryKindFilter, MediaLibrarySort, MediaLibraryStatusFilter,
};

use crate::anchor_card::AnchorCard;
use crate::icons::{icon, Icon};
use crate::messages::{Message, Tab};
use crate::motion::PosterSource;
use crate::theme::{
    badge_style, input_style, panel_style, pill_button_style, primary_cta_style, smoked_panel_style,
    stage_panel_style, PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_CAPSULE,
    RADIUS_CARD,
};
use crate::views::cards::{
    card_size_control, empty_state_medallion, library_poster_grid, poster_grid, section_rail,
    skeleton_home_view, skeleton_poster_grid,
};
use crate::views::{truncate_for_width, ViewState};
use crate::widgets::controls::{meta_pill, page_header};

mod poster_deck;

pub fn build_home_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let mut col = column![].spacing(24);

    if s.home_loading && s.daily.items.is_empty() && s.resume_items.is_empty() && s.home_shelves.is_empty() {
        col = col.push(skeleton_home_view(s.motion.skeleton_phase, p));
        return col.into();
    }

    if !s.daily.items.is_empty() {
        let idx = s.hero_index % s.daily.items.len();
        col = col.push(build_hero_stage(&HeroStage {
            palette: p,
            width: s.window_size.width,
            daily: s.daily,
            home_loading: s.home_loading,
            motion: s.motion,
            images: s.images,
            poster_accent: s.poster_accent,
        }, idx));
    } else if !s.resume_items.is_empty() || !s.home_shelves.is_empty() {
        col = col.push(page_header(
            "每日推荐",
            "暂无可推荐的影片",
            None,
            Some(
                button(text(if s.daily.loading { "正在加载…" } else { "换一批" }).size(12))
                    .on_press_maybe((!s.daily.loading).then_some(Message::ShufflePicks))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([8, 16])
                    .into(),
            ),
            p,
        ));
    }

    if !s.resume_items.is_empty() {
        col = col.push(section_rail(
            "rail_resume",
            "继续观看",
            s.resume_items,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Rail("rail_resume")),
            p,
            s.window_size.width,
            s.settings.card_width_px.clamp(128.0, 220.0),
            s.rail_offsets.get("rail_resume").copied().unwrap_or(0.0),
            s.rail_max_extents.get("rail_resume").copied(),
            s.shift_held,
        ));
    }

    const SHELF_IDS: [&str; 8] = [
        "rail_shelf_0",
        "rail_shelf_1",
        "rail_shelf_2",
        "rail_shelf_3",
        "rail_shelf_4",
        "rail_shelf_5",
        "rail_shelf_6",
        "rail_shelf_7",
    ];
    for (i, shelf) in s.home_shelves.iter().enumerate() {
        if !shelf.items.is_empty() {
            let rid = SHELF_IDS[i.min(SHELF_IDS.len() - 1)];
            col = col.push(section_rail(
                rid,
                &shelf.title,
                &shelf.items,
                s.images,
                s.motion,
                s.motion.hidden_card(PosterSource::Rail(rid)),
                p,
                s.window_size.width,
                s.settings.card_width_px.clamp(128.0, 220.0),
                s.rail_offsets.get(rid).copied().unwrap_or(0.0),
                s.rail_max_extents.get(rid).copied(),
                s.shift_held,
            ));
        }
    }

    if s.daily.items.is_empty() && s.resume_items.is_empty() && s.home_shelves.is_empty() {
        col = col.push(
            container(
                column![
                    empty_state_medallion(Icon::Home, p.accent, p),
                    text("暂无内容").size(16).font(FONT_DISPLAY).color(p.text_primary),
                    text("点击「刷新片库」或切换到「媒体库」浏览全部影片。")
                        .size(13)
                        .color(p.text_secondary),
                    button(text("刷新片库").size(12))
                        .on_press(Message::RefreshHome)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([8, 16]),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .padding(36)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .style(move |_| panel_style(p, RADIUS_CARD)),
        );
    }

    col.into()
}

const POSTER_W: f32 = 188.0;
const POSTER_H: f32 = 282.0;
const STAGE_H: f32 = POSTER_H + 56.0;

struct HeroStage<'a> {
    palette: PeekPalette,
    width: f32,
    daily: &'a crate::recommendations::DailyPicks,
    home_loading: bool,
    motion: &'a crate::motion::MotionState,
    images: &'a std::collections::HashMap<String, Handle>,
    poster_accent: Option<[f32; 3]>,
}

fn build_hero_stage<'a>(s: &HeroStage<'a>, active_idx: usize) -> Element<'a, Message> {
    let item = &s.daily.items[active_idx];
    let total = s.daily.items.len();
    let p = s.palette;
    let ambient = s.poster_accent.unwrap_or(s.motion.cur_glow_a);
    let compact = s.width < 900.0;
    let (pad, gap) = if compact { (20.0, 0.0) } else { (32.0, 12.0) };
    let outer = super::shell::content_padding(s.width, 0.0);
    let stage_w = (s.width - outer.left - outer.right).min(crate::theme::BROWSE_MAX_WIDTH);
    let deck_w = (stage_w - pad - gap - if compact { 322.0 } else { 376.0 }).clamp(294.0, 448.0);
    let info_w = stage_w - pad - gap - deck_w;
    let title_size = if compact { 26.0 } else { 32.0 };

    let mut badges = row![
        container(text("每日推荐").size(11).color(p.accent_light))
            .padding([3, 9])
            .style(move |_| badge_style(p.accent_soft, Color { a: 0.35, ..p.accent }, RADIUS_BADGE)),
        meta_pill(item.kind.label().to_string(), p, None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if let Some(y) = item.production_year {
        badges = badges.push(meta_pill(y.to_string(), p, None));
    }
    if let Some(r) = item.community_rating {
        badges = badges.push(meta_pill(format!("★ {r:.1}"), p, Some(p.rating_gold)));
    }
    if let Some(ms) = item.run_time_ms {
        badges = badges.push(meta_pill(format!("{} 分钟", ms / 60_000), p, Some(p.text_muted)));
    }

    let overview = item
        .overview
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("打开详情查看演员、剧集与相似推荐。")
        .replace(['\n', '\r'], " ");

    let cta_label = if item.resume_position_ms > 0 {
        "继续播放"
    } else {
        "立即播放"
    };

    let actions = row![
        button(
            row![icon(Icon::Play, 15.0, p.on_accent), text(cta_label).size(14)]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .on_press(Message::TriggerPlayPlaceholder(item.clone()))
        .style(primary_cta_style(p, RADIUS_CAPSULE))
        .padding([12, if compact { 15 } else { 26 }]),
        button(text("查看详情").size(13))
            .on_press(Message::OpenDetail(item.clone(), None))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
        .padding([11, if compact { 12 } else { 20 }]),
        button(
            row![
                icon(
                    if item.favorite { Icon::HeartFilled } else { Icon::Heart },
                    14.0,
                    if item.favorite { p.favorite_rose } else { p.text_secondary },
                ),
                text(if item.favorite { "已收藏" } else { "收藏" }).size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .on_press(Message::ToggleFavorite(item.clone()))
        .style(pill_button_style(p, item.favorite, RADIUS_CAPSULE))
        .padding([11, if compact { 12 } else { 18 }]),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    // Real numbered pager (no decorative meaningless dots, per home.md)
    let pager = row![
        button(icon(Icon::ChevronLeft, 14.0, p.text_secondary))
            .on_press_maybe((total > 1).then_some(Message::HeroStep(-1)))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([5, 8]),
        text(format!("{} / {}", active_idx + 1, total))
            .size(11)
            .font(FONT_MONO)
            .color(p.text_muted),
        button(icon(Icon::ChevronRight, 14.0, p.text_secondary))
            .on_press_maybe((total > 1).then_some(Message::HeroStep(1)))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([5, 8]),
        Space::new().width(10),
        button(
            row![
                icon(Icon::Refresh, 13.0, p.text_secondary),
                text(if s.daily.loading { "更换中…" } else { "换一批" }).size(11)
            ]
                .spacing(5)
                .align_y(Alignment::Center),
        )
        .on_press_maybe((!s.daily.loading && !s.home_loading).then_some(Message::ShufflePicks))
        .style(pill_button_style(p, false, RADIUS_CAPSULE))
        .padding([5, 12]),
        button(text(if s.home_loading { "刷新中…" } else { "刷新片库" }).size(11))
        .on_press_maybe((!s.daily.loading && !s.home_loading).then_some(Message::RefreshHome))
        .style(pill_button_style(p, false, RADIUS_CAPSULE))
        .padding([5, 12]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let info_col = column![
        badges,
        text(truncate_for_width(&item.name, info_w * 0.91, title_size))
            .size(title_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .font(FONT_DISPLAY)
            .color(p.text_primary),
        text(truncate_for_width(&overview, info_w * 0.96, 14.0))
            .size(14)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(p.text_secondary),
        Space::new().height(4),
        actions,
        Space::new().height(12),
        pager,
    ]
    .spacing(12)
    .width(Length::Fill);

    let stage = container(
        row![info_col, poster_deck::build(s, active_idx, deck_w)]
            .spacing(gap)
            .align_y(Alignment::Center)
            .height(STAGE_H)
            .padding(Padding { left: pad, ..Padding::ZERO }),
    )
    .width(Length::Fill)
    .style(move |_| stage_panel_style(p, ambient));

    // Both detail buttons fly from the actual front poster, never the whole stack.
    let anchored = AnchorCard::new(stage, PosterSource::Hero, |layout| {
        layout
            .children()
            .next()
            .and_then(|row| row.children().nth(1))
            .map(|deck| poster_deck::front_rect(deck.bounds()))
    });
    mouse_area(anchored)
        .on_enter(Message::HeroHover(true))
        .on_exit(Message::HeroHover(false))
        .into()
}

pub fn build_library_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;

    let mut views_row = row![].spacing(8);
    for v in s.library_views {
        let selected = s.lib_parent_id == Some(v.id.as_str());
        views_row = views_row.push(
            button(text(&v.name).size(12))
                .on_press(Message::LibrarySelectView(Some(v.id.clone())))
                .style(pill_button_style(p, selected, RADIUS_CAPSULE))
                .padding([7, 14]),
        );
    }
    if s.library_views.is_empty() {
        views_row = views_row.push(
            button(text("全部库").size(12))
                .on_press(Message::LibrarySelectView(None))
                .style(pill_button_style(p, s.lib_parent_id.is_none(), RADIUS_CAPSULE))
                .padding([7, 14]),
        );
    }

    // Breadcrumb path bar above toolbar (matching original Flutter media_library_page.dart)
    let breadcrumb: Option<Element<'a, Message>> = if !s.lib_path.is_empty() {
        let mut crumbs = row![].spacing(4).align_y(Alignment::Center);
        for (idx, node) in s.lib_path.iter().enumerate() {
            if idx > 0 {
                crumbs = crumbs.push(icon(Icon::ChevronRight, 14.0, p.text_muted));
            }
            let is_last = idx + 1 == s.lib_path.len();
            if is_last {
                crumbs = crumbs.push(
                    container(
                        text(&node.name)
                            .size(12)
                            .color(p.text_primary),
                    )
                    .padding([4, 8]),
                );
            } else {
                crumbs = crumbs.push(
                    button(text(&node.name).size(12).color(p.text_secondary))
                        .on_press(Message::LibraryBreadcrumbSelect(idx))
                        .padding([4, 8])
                        .style(|_, _| button::Style {
                            background: None,
                            ..Default::default()
                        }),
                );
            }
        }
        Some(crumbs.into())
    } else {
        None
    };

    // Active filter count badge
    let mut filter_count = 0usize;
    if s.lib_kind != MediaLibraryKindFilter::All {
        filter_count += 1;
    }
    if s.lib_status != MediaLibraryStatusFilter::All {
        filter_count += 1;
    }
    if !s.lib_year.trim().is_empty() {
        filter_count += 1;
    }
    if !s.lib_search.trim().is_empty() {
        filter_count += 1;
    }

    let sort_label = match s.lib_sort {
        MediaLibrarySort::SortName => "名称",
        MediaLibrarySort::DateCreatedDesc => "最新添加",
        MediaLibrarySort::PremiereDateDesc => "上映日期",
        MediaLibrarySort::CommunityRatingDesc => "评分",
        MediaLibrarySort::Random => "随机",
    };

    let filter_label = if filter_count == 0 {
        "筛选".to_string()
    } else {
        format!("筛选 · {filter_count}")
    };

    let avail_w = super::shell::browse_avail_width(s.window_size.width);
    let size_ctl = card_size_control(
        avail_w,
        s.settings.card_width_px,
        s.window_size.width < 960.0,
        p,
    );

    // Original compact 4-segment toolbar: 排序 → 筛选(弹窗) → 卡片尺寸 → 选择
    let filters = container(
        row![
            button(
                row![
                    icon(Icon::Sort, 15.0, p.text_primary),
                    text(format!("排序：{sort_label}")).size(12.5).color(p.text_primary),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::LibraryToggleSortMenu)
            .style(pill_button_style(p, s.lib_sort_menu_open, RADIUS_CAPSULE))
            .padding([8, 14]),
            button(
                row![
                    icon(
                        Icon::Filter,
                        15.0,
                        if filter_count > 0 || s.lib_filter_dialog_open {
                            p.accent_light
                        } else {
                            p.text_primary
                        },
                    ),
                    text(filter_label).size(12.5),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::LibraryOpenFilterDialog)
            .style(pill_button_style(p, filter_count > 0 || s.lib_filter_dialog_open, RADIUS_CAPSULE))
            .padding([8, 14]),
            Space::new().width(Length::Fill),
            size_ctl,
            button(
                row![
                    icon(
                        Icon::SelectAll,
                        14.0,
                        if s.lib_bulk_mode {
                            p.accent_light
                        } else {
                            p.text_secondary
                        },
                    ),
                    text(if s.lib_bulk_mode { "退出选择" } else { "选择" }).size(12),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::LibraryToggleBulkMode)
            .style(pill_button_style(p, s.lib_bulk_mode, RADIUS_CAPSULE))
            .padding([7, 14]),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |_| panel_style(p, RADIUS_CARD));

    let mut sub = if filter_count > 0 {
        format!("共 {} 项 · 已启用 {} 项筛选", s.lib_total, filter_count)
    } else {
        format!("共 {} 项", s.lib_total)
    };
    if s.lib_loading && !s.lib_items.is_empty() { sub.push_str(" · 正在同步"); }
    let clear_btn: Option<Element<'a, Message>> = if filter_count > 0 {
        Some(
            button(text("清除筛选").size(12))
                .on_press(Message::LibraryClearFilters)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([7, 14])
                .into(),
        )
    } else {
        None
    };

    let mut col = column![
        page_header("MEDIA LIBRARY", "媒体库", Some(sub), clear_btn, p),
        views_row,
    ]
    .spacing(14);
    if let Some(bc) = breadcrumb {
        col = col.push(bc);
    }
    col = col.push(filters);

    if s.lib_loading && s.lib_items.is_empty() {
        col = col.push(skeleton_poster_grid(
            12,
            avail_w,
            s.settings.card_width_px,
            false,
            s.motion.skeleton_phase,
            p,
        ));
    } else if s.lib_items.is_empty() {
        col = col.push(
            container(
                column![
                    empty_state_medallion(Icon::Filter, p.accent, p),
                    text("没有匹配的媒体内容").size(16).font(FONT_DISPLAY).color(p.text_primary),
                    button(text("清除筛选条件").size(13))
                        .on_press(Message::LibraryClearFilters)
                        .style(primary_cta_style(p, RADIUS_CAPSULE))
                        .padding([9, 20]),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(40)
            .align_x(Alignment::Center)
            .style(move |_| panel_style(p, RADIUS_CARD)),
        );
    } else {
        col = col.push(library_poster_grid(
            s.lib_items,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Grid),
            p,
            avail_w,
            s.settings.card_width_px,
            s.lib_bulk_mode,
            s.lib_selected,
        ));
    }

    if s.lib_items.len() < s.lib_total {
        col = col.push(
            container(
                button(text(if s.lib_loading { "加载中..." } else { "加载更多" }).size(13))
                    .on_press(Message::LibraryLoadMore)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([10, 28]),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding([10, 0]),
        );
    }

    col.into()
}

pub fn build_bulk_action_bar<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let count = s.lib_selected.len();
    container(
        row![
            text(format!("已选 {count} 项"))
                .size(12)
                .font(FONT_MONO)
                .color(p.accent_light),
            button(text("全选已加载").size(12))
                .on_press(Message::LibrarySelectAll)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([6, 12]),
            button(
                row![icon(Icon::HeartFilled, 13.0, p.favorite_rose), text("收藏").size(12)]
                    .spacing(5)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::LibraryBulkFavorite(true))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([6, 12]),
            button(
                row![icon(Icon::Check, 13.0, p.success), text("标记已看").size(12)]
                    .spacing(5)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::LibraryBulkPlayed(true))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([6, 12]),
            button(text("退出").size(12))
                .on_press(Message::LibraryToggleBulkMode)
                .style(pill_button_style(p, false, RADIUS_CAPSULE))
                .padding([6, 12]),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([8, 14]),
    )
    .style(move |_| smoked_panel_style(p, RADIUS_CAPSULE))
    .into()
}

pub fn build_search_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let avail_w = super::shell::browse_avail_width(s.window_size.width);
    let size_ctl = card_size_control(
        avail_w,
        s.settings.card_width_px,
        s.window_size.width < 960.0,
        p,
    );
    let mut col = column![
        page_header("GLOBAL SEARCH", "全局搜索", None, Some(size_ctl), p),
        row![
            text_input("输入电影、剧集或演员名...", s.search_input)
                .on_input(Message::SearchInputChanged)
                .on_submit(Message::SearchSubmit)
                .style(input_style(p))
                .padding([12, 16])
                .width(Length::Fill),
            button(
                row![icon(Icon::Search, 14.0, p.on_accent), text("搜索").size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::SearchSubmit)
            .style(primary_cta_style(p, RADIUS_CAPSULE))
            .padding([12, 24]),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(18);

    if !s.search_history.is_empty() {
        let mut hist = row![text("历史").size(12).color(p.text_muted)].spacing(8).align_y(Alignment::Center);
        for q in s.search_history.iter().take(8) {
            hist = hist.push(
                button(text(q).size(12))
                    .on_press(Message::SearchPickHistory(q.clone()))
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([5, 12]),
            );
        }
        col = col.push(hist);
    }

    if s.search_loading && s.search_results.is_empty() {
        col = col.push(skeleton_poster_grid(
            6,
            avail_w,
            s.settings.card_width_px,
            false,
            s.motion.skeleton_phase,
            p,
        ));
    } else if !s.search_results.is_empty() {
        col = col.push(poster_grid(
            s.search_results,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Grid),
            p,
            avail_w,
            s.settings.card_width_px,
            false,
            s.lib_selected,
        ));
    }

    col.into()
}

pub fn build_favorites_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let avail_w = super::shell::browse_avail_width(s.window_size.width);
    let size_ctl = card_size_control(
        avail_w,
        s.settings.card_width_px,
        s.window_size.width < 960.0,
        p,
    );
    let trailing: Element<'a, Message> = if s.has_undo_unfav {
        row![
            button(text("撤销上次取消").size(12))
                .on_press(Message::UndoUnfavorite)
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([8, 16]),
            size_ctl,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    } else {
        size_ctl
    };

    let mut col = column![
        page_header(
            "YOUR COLLECTION",
            "收藏",
            Some(format!("共 {} 项", s.favorites.len())),
            Some(trailing),
            p,
        ),
    ]
    .spacing(18);

    if s.favorites_loading && s.favorites.is_empty() {
        col = col.push(skeleton_poster_grid(
            12,
            avail_w,
            s.settings.card_width_px,
            false,
            s.motion.skeleton_phase,
            p,
        ));
    } else if s.favorites.is_empty() {
        col = col.push(
            container(
                column![
                    empty_state_medallion(Icon::Heart, p.favorite_rose, p),
                    text("还没有收藏影片").size(16).font(FONT_DISPLAY).color(p.text_primary),
                    text("在影片详情页或右键菜单点击收藏，即可在这里快速找回。")
                        .size(13)
                        .color(p.text_secondary),
                    button(text("去媒体库看看").size(13))
                        .on_press(Message::SwitchTab(Tab::Library))
                        .style(primary_cta_style(p, RADIUS_CAPSULE))
                        .padding([9, 22]),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding { top: 44.0, right: 24.0, bottom: 44.0, left: 24.0 })
            .align_x(Alignment::Center)
            .style(move |_| panel_style(p, RADIUS_CARD)),
        );
    } else {
        col = col.push(poster_grid(
            s.favorites,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Grid),
            p,
            avail_w,
            s.settings.card_width_px,
            false,
            s.lib_selected,
        ));
    }

    col.into()
}

pub fn build_actors_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let avail_w = super::shell::browse_avail_width(s.window_size.width);
    let size_ctl = card_size_control(
        avail_w,
        s.settings.card_width_px,
        s.window_size.width < 960.0,
        p,
    );
    let mut col = column![
        page_header(
            "CAST & CREW",
            "演员",
            Some(format!("共 {} 位", s.actors_total)),
            Some(size_ctl),
            p,
        ),
        if s.actors_loading && s.actors.is_empty() {
            skeleton_poster_grid(
                12,
                avail_w,
                s.settings.card_width_px,
                true,
                s.motion.skeleton_phase,
                p,
            )
        } else {
            poster_grid(
                s.actors,
                s.images,
                s.motion,
                s.motion.hidden_card(PosterSource::Grid),
                p,
                avail_w,
                s.settings.card_width_px,
                false,
                s.lib_selected,
            )
        },
    ]
    .spacing(18);

    if s.actors.len() < s.actors_total {
        col = col.push(
            container(
                button(text(if s.actors_loading { "加载中..." } else { "加载更多演员" }).size(13))
                    .on_press(Message::ActorsLoadMore)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([10, 28]),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center),
        );
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::MotionState;
    use crate::recommendations::DailyPicks;
    use iced::advanced::{layout::Limits, widget::Tree, Layout, Shell};
    use iced::{mouse, Event, Point, Size};
    use peek_domain::{AppThemePreset, MediaItem};

    #[test]
    fn daily_deck_clicks_resolve_the_visible_layer_and_anchor_the_front_poster() {
        let renderer = super::super::tests::test_renderer();
        let motion = MotionState::new([0.0; 3], [0.0; 3]);
        let images = Default::default();
        for count in 1..=5 {
            let daily = DailyPicks {
                items: (0..count).map(|i| MediaItem {
                    id: i.to_string(),
                    name: format!("测试影片 {i}"),
                    ..Default::default()
                }).collect(),
                ..Default::default()
            };
            for width in [720.0, 1280.0] {
                let s = HeroStage {
                    daily: &daily, images: &images, motion: &motion, width,
                    palette: PeekPalette::for_preset(AppThemePreset::MorandiLightSage),
                    home_loading: false, poster_accent: None,
                };
                let mut stage = build_hero_stage(&s, count - 1);
                let mut tree = Tree::new(stage.as_widget());
                let size = Size::new(width - 64.0, STAGE_H);
                let node = stage.as_widget_mut().layout(&mut tree, &renderer, &Limits::new(Size::ZERO, size));
                assert_eq!(node.size(), size);
                let layout = Layout::new(&node);
                let front_x = size.width - 32.0 - POSTER_W;
                for layer in 0..count.min(3) {
                    let pos = match layer {
                        0 => Point::new(front_x + 90.0, STAGE_H * 0.5),
                        1 => Point::new(front_x + POSTER_W + 14.0, 92.0),
                        _ => Point::new(front_x - 24.0, 92.0),
                    };
                    let mut messages = Vec::new();
                    for event in [mouse::Event::ButtonPressed(mouse::Button::Left),
                                  mouse::Event::ButtonReleased(mouse::Button::Left)] {
                        stage.as_widget_mut().update(
                            &mut tree, &Event::Mouse(event), layout, mouse::Cursor::Available(pos),
                            &renderer, &mut iced::advanced::clipboard::Null, &mut Shell::new(&mut messages),
                            &layout.bounds(),
                        );
                    }
                    messages.retain(|m| !matches!(m, Message::HeroHover(_)));
                    if layer == 0 {
                        let [Message::OpenDetail(item, Some(anchor))] = messages.as_slice() else {
                            panic!("front click at {pos:?} produced {messages:?}");
                        };
                        assert_eq!(item.id, (count - 1).to_string());
                        assert_eq!(anchor.source, PosterSource::Hero);
                        let rect = anchor.window_rect([pos.x, pos.y]);
                        assert_eq!((rect.x, rect.y, rect.w, rect.h), (front_x, 28.0, 188.0, 282.0));
                    } else {
                        let direction = if layer == 1 { 1 } else { -1 };
                        assert!(matches!(messages.as_slice(), [Message::HeroStep(i)] if *i == direction),
                            "back click at {pos:?} produced {messages:?}");
                    }
                }
            }
        }
    }
}
