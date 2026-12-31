//! Browse views: Home (Hero Stage + horizontal rails), Library (sort/filter/density/bulk bar),
//! Search results, Favorites (undo + empty CTA), and Actors grid.

use iced::widget::image::Handle;
use iced::widget::{button, column, container, image, mouse_area, row, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Padding};
use peek_domain::{
    MediaItem, MediaLibraryKindFilter, MediaLibrarySort, MediaLibraryStatusFilter,
};

use crate::anchor_card::AnchorCard;
use crate::icons::{icon, Icon};
use crate::image_cache::cache_key_for_url;
use crate::messages::{LibraryDensity, Message, Tab};
use crate::motion::PosterSource;
use crate::theme::{
    badge_style, input_style, panel_style, pill_button_style, primary_cta_style, smoked_panel_style,
    stage_panel_style, PeekPalette, FONT_DISPLAY, FONT_MONO, RADIUS_BADGE, RADIUS_CAPSULE,
    RADIUS_CARD, RADIUS_INPUT,
};
use crate::views::cards::{
    empty_state_medallion, placeholder_box, poster_grid, section_rail, skeleton_home_view,
    skeleton_poster_grid,
};
use crate::views::{truncate_title, ViewState};
use crate::widgets::controls::{meta_pill, page_header};

pub fn build_home_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let mut col = column![].spacing(24);

    if s.home_loading && s.resume_items.is_empty() && s.home_shelves.is_empty() {
        col = col.push(skeleton_home_view(s.motion.skeleton_phase, p));
        return col.into();
    }

    let mut heroes: Vec<&MediaItem> = Vec::new();
    for item in s.resume_items {
        if heroes.len() >= 5 {
            break;
        }
        heroes.push(item);
    }
    if heroes.len() < 5 {
        for shelf in s.home_shelves {
            for item in &shelf.items {
                if heroes.len() >= 5 {
                    break;
                }
                if !heroes.iter().any(|x| x.id == item.id) {
                    heroes.push(item);
                }
            }
        }
    }

    if !heroes.is_empty() {
        let idx = s.hero_index % heroes.len();
        col = col.push(build_hero_stage(s, heroes[idx], idx, heroes.len()));
    } else {
        col = col.push(page_header(
            "SCREENING ROOM",
            "首页",
            Some("尚未加载到片库内容，点击刷新试试。".into()),
            Some(
                button(
                    row![icon(Icon::Refresh, 14.0, p.text_primary), text("刷新片库").size(12)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::RefreshHome)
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
                s.rail_offsets.get(rid).copied().unwrap_or(0.0),
                s.rail_max_extents.get(rid).copied(),
                s.shift_held,
            ));
        }
    }

    if s.resume_items.is_empty() && s.home_shelves.is_empty() {
        col = col.push(
            container(
                column![
                    empty_state_medallion(Icon::Home, p.accent, p),
                    text("暂无内容").size(16).font(FONT_DISPLAY).color(p.text_primary),
                    text("点击「刷新片库」或切换到「媒体库」浏览全部影片。")
                        .size(13)
                        .color(p.text_secondary),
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

fn build_hero_stage<'a>(
    s: &ViewState<'a>,
    item: &'a MediaItem,
    active_idx: usize,
    total: usize,
) -> Element<'a, Message> {
    let p = s.palette;
    let ambient = s.poster_accent.unwrap_or(s.motion.cur_glow_a);

    let poster_w = 188.0;
    let poster_h = 282.0;
    let poster: Element<'a, Message> = if s.motion.hidden_card(PosterSource::Hero) == Some(item.id.as_str()) {
        Space::new().width(poster_w).height(poster_h).into()
    } else if let Some(uri) = &item.image_uri {
        let key = cache_key_for_url(uri);
        if let Some(h) = s.images.get(&key) {
            image(h.clone())
                .width(Length::Fixed(poster_w))
                .height(Length::Fixed(poster_h))
                .content_fit(ContentFit::Cover)
                .border_radius(RADIUS_CARD)
                .into()
        } else {
            placeholder_box(poster_w, poster_h, &item.name, p)
        }
    } else {
        placeholder_box(poster_w, poster_h, &item.name, p)
    };

    let framed_poster = container(poster).style(move |_| iced::widget::container::Style {
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: RADIUS_CARD.into(),
        },
        shadow: iced::Shadow {
            color: if p.is_light {
                Color::from_rgba(0.16, 0.15, 0.13, 0.22)
            } else {
                Color::from_rgba(ambient[0], ambient[1], ambient[2], 0.34)
            },
            offset: iced::Vector::new(0.0, 12.0),
            blur_radius: 30.0,
        },
        ..Default::default()
    });

    let mut badges = row![
        container(text("FEATURED").size(10).font(FONT_MONO).color(p.accent_light))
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
        .map(|t| truncate_title(t, 120))
        .unwrap_or_else(|| "点击「立即播放」进入沉浸影院，或打开详情查看演员、剧集与相似推荐。".into());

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
        .padding([12, 26]),
        button(text("查看详情").size(13))
            .on_press(Message::OpenDetail(item.clone(), None))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([11, 20]),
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
        .padding([11, 18]),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    // Real resume progress rail (only strong linear ornament on Home, per home.md)
    let progress_rail: Element<'a, Message> = if let Some(dur) = item.run_time_ms {
        if dur > 0 && item.resume_position_ms > 0 {
            let pct = (item.resume_position_ms as f32 / dur as f32).clamp(0.04, 1.0);
            container(
                container(Space::new().width(Length::Fixed(280.0 * pct)).height(Length::Fixed(3.0)))
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.accent)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            )
            .width(Length::Fixed(280.0))
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(p.track_bg)),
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

    // Real numbered pager (no decorative meaningless dots, per home.md)
    let pager = row![
        button(icon(Icon::ChevronLeft, 14.0, p.text_secondary))
            .on_press(Message::HeroSelect((active_idx + total - 1) % total))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([5, 8]),
        text(format!("{} / {}", active_idx + 1, total))
            .size(11)
            .font(FONT_MONO)
            .color(p.text_muted),
        button(icon(Icon::ChevronRight, 14.0, p.text_secondary))
            .on_press(Message::HeroSelect((active_idx + 1) % total))
            .style(pill_button_style(p, false, RADIUS_CAPSULE))
            .padding([5, 8]),
        Space::new().width(10),
        button(
            row![icon(Icon::Refresh, 13.0, p.text_secondary), text("刷新片库").size(11)]
                .spacing(5)
                .align_y(Alignment::Center),
        )
        .on_press(Message::RefreshHome)
        .style(pill_button_style(p, false, RADIUS_CAPSULE))
        .padding([5, 12]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let info_col = column![
        badges,
        text(truncate_title(&item.name, 40))
            .size(32)
            .font(FONT_DISPLAY)
            .color(p.text_primary),
        text(overview).size(14).color(p.text_secondary),
        Space::new().height(4),
        actions,
        progress_rail,
        Space::new().height(4),
        pager,
    ]
    .spacing(12)
    .width(Length::Fill);

    let stage = container(
        row![info_col, framed_poster]
            .spacing(32)
            .align_y(Alignment::Center)
            .padding([28, 32]),
    )
    .width(Length::Fill)
    .style(move |_| stage_panel_style(p, ambient));

    // The detail action lives in the first column, the actual artwork in the second.
    let anchored = AnchorCard::new(stage, PosterSource::Hero, |layout| {
        layout
            .children()
            .next()
            .and_then(|row| row.children().nth(1))
            .map(|poster| poster.bounds())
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

    let density_track = container(
        row![
            density_btn(LibraryDensity::Loose, s.lib_density, p),
            density_btn(LibraryDensity::Standard, s.lib_density, p),
            density_btn(LibraryDensity::Compact, s.lib_density, p),
        ]
        .spacing(2),
    )
    .padding(4) // concentric: 4px + 8px = 12px input radius
    .style(move |_| iced::widget::container::Style {
        background: Some(Background::Color(p.tonal_surface)),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: RADIUS_INPUT.into(),
        },
        ..Default::default()
    });

    // Original compact 4-segment toolbar: 排序 → 筛选(弹窗) → 密度 → 选择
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
            density_track,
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

    let sub = if filter_count > 0 {
        format!("共 {} 项 · 已启用 {} 项筛选", s.lib_total, filter_count)
    } else {
        format!("共 {} 项", s.lib_total)
    };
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
            s.lib_density.card_width(),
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
        col = col.push(poster_grid(
            s.lib_items,
            s.images,
            s.motion,
            s.motion.hidden_card(PosterSource::Grid),
            p,
            s.lib_density.card_width(),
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

fn density_btn<'a>(d: LibraryDensity, cur: LibraryDensity, p: PeekPalette) -> Element<'a, Message> {
    let active = d == cur;
    button(text(d.label()).size(11))
        .on_press(Message::LibrarySetDensity(d))
        .style(pill_button_style(p, active, RADIUS_BADGE))
        .padding([4, 9])
        .into()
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
    let mut col = column![
        page_header("GLOBAL SEARCH", "全局搜索", None, None, p),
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
            158.0,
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
            158.0,
            false,
            s.lib_selected,
        ));
    }

    col.into()
}

pub fn build_favorites_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let undo_btn: Option<Element<'a, Message>> = if s.has_undo_unfav {
        Some(
            button(text("撤销上次取消").size(12))
                .on_press(Message::UndoUnfavorite)
                .style(primary_cta_style(p, RADIUS_CAPSULE))
                .padding([8, 16])
                .into(),
        )
    } else {
        None
    };

    let mut col = column![
        page_header(
            "YOUR COLLECTION",
            "收藏",
            Some(format!("共 {} 项", s.favorites.len())),
            undo_btn,
            p,
        ),
    ]
    .spacing(18);

    if s.favorites_loading && s.favorites.is_empty() {
        col = col.push(skeleton_poster_grid(
            12,
            158.0,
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
            158.0,
            false,
            s.lib_selected,
        ));
    }

    col.into()
}

pub fn build_actors_page<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let mut col = column![
        page_header(
            "CAST & CREW",
            "演员",
            Some(format!("共 {} 位", s.actors_total)),
            None,
            p,
        ),
        if s.actors_loading && s.actors.is_empty() {
            skeleton_poster_grid(12, 152.0, true, s.motion.skeleton_phase, p)
        } else {
            poster_grid(
                s.actors,
                s.images,
                s.motion,
                s.motion.hidden_card(PosterSource::Grid),
                p,
                152.0,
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

pub fn _unused_h(_h: &Handle) {}
