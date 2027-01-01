//! Root window shell: `AmbientBackdrop`, real `uBackdrop` top bar + floating 6-slot dock
//! (magnifying icons + `Ctrl+B` compact toggle), edge scrims, poster flight,
//! and floating modals (live search dropdown, context menu, `38px` confirm dialog, Quick Connect).

use std::time::Duration;

use iced::gradient::Linear;
use iced::widget::image::Handle;
use iced::widget::shader::{self, Shader};
use iced::widget::{
    button, container, float, mouse_area, row, scrollable, stack, text, text_input, tooltip, Id, Space,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Radians, Rectangle,
};
use peek_domain::AppThemePreset;
use peek_gpu::{AmbientBackdropPrimitive, RealDomeTransitionPrimitive};

use crate::icons::{icon, Icon};
use crate::messages::{Message, Page, Tab};
use crate::motion::PosterSource;
use crate::theme::{
    bare_input_style, dock_item_style, pill_button_style, smoked_panel_style, PeekPalette,
    BROWSE_MAX_WIDTH, DETAIL_MAX_WIDTH, FONT_DISPLAY, OPERATE_MAX_WIDTH, RADIUS_CAPSULE,
    RADIUS_CARD,
};
use crate::views::cards::ARTWORK_RADIUS;
use crate::views::{browse, detail, dock, player, system, truncate_title, ViewState};
use crate::widgets::controls::{glass_capsule_alpha, keycap, window_rim};
use crate::widgets::hover_button::hover_btn;
use crate::widgets::dialogs::{
    confirm_dialog, context_menu, library_filter_dialog, library_sort_menu, quick_connect_dialog,
    search_dropdown, shortcuts_modal, update_dialog, settings_menu,
};
use crate::widgets::motion_surface::MotionSurface;
use crate::widgets::smooth_scroll::{OverscrollTranslate, SmoothScrollArea};

/// Height of the floating top strip (`40px` content + `2 × 7px` padding). Overlays that catch
/// outside clicks start below it so top-bar controls (including the search input) stay interactive.
pub const TOP_STRIP_HEIGHT: f32 = 54.0;
/// Widget id of the top-bar search input (the only search input; focused when the dropdown opens).
pub const SEARCH_INPUT_ID: &str = "top_search";

pub(super) fn content_padding(window_width: f32, bottom: f32) -> Padding {
    let side = if window_width < 720.0 { 20.0 } else { 32.0 };
    Padding {
        top: TOP_STRIP_HEIGHT + 14.0,
        right: side,
        bottom,
        left: side,
    }
}

pub(crate) fn browse_avail_width(window_width: f32) -> f32 {
    let pad = content_padding(window_width, 0.0);
    (window_width - pad.left - pad.right)
        .min(BROWSE_MAX_WIDTH)
        .max(240.0)
}

pub(super) fn content_frame<'a>(
    body: Element<'a, Message>,
    max_width: f32,
    window_width: f32,
    bottom: f32,
) -> Element<'a, Message> {
    container(container(body).max_width(max_width).width(Length::Fill))
        .center_x(Length::Fill)
        .padding(content_padding(window_width, bottom))
        .into()
}

pub fn build_app<'a>(s: ViewState<'a>) -> Element<'a, Message> {
    if matches!(s.page, Page::Player) {
        let player_el = player::build_immersive_player_page(&s);
        return if s.rounded_window {
            stack![player_el, window_rim(s.palette)].into()
        } else {
            player_el
        };
    }

    let p = s.palette;
    let m = s.motion;
    let (body, max_w): (Element<'a, Message>, f32) = match s.page {
        Page::Player => unreachable!(),
        Page::Tab(Tab::Home) => {
            if s.session.is_none() {
                (system::build_login_page(&s), 640.0)
            } else {
                (browse::build_home_page(&s), BROWSE_MAX_WIDTH)
            }
        }
        Page::Tab(Tab::Library) => {
            if s.session.is_none() {
                (system::build_login_page(&s), 640.0)
            } else {
                (browse::build_library_page(&s), BROWSE_MAX_WIDTH)
            }
        }
        Page::Tab(Tab::Favorites) => {
            if s.session.is_none() {
                (system::build_login_page(&s), 640.0)
            } else {
                (browse::build_favorites_page(&s), BROWSE_MAX_WIDTH)
            }
        }
        Page::Tab(Tab::Actors) => {
            if s.session.is_none() {
                (system::build_login_page(&s), 640.0)
            } else {
                (browse::build_actors_page(&s), BROWSE_MAX_WIDTH)
            }
        }
        Page::Tab(Tab::Local) => (system::build_local_page(&s), OPERATE_MAX_WIDTH),
        Page::Tab(Tab::Settings) => (system::build_settings_page(&s), OPERATE_MAX_WIDTH),
        Page::Search => (browse::build_search_page(&s), BROWSE_MAX_WIDTH),
        Page::Detail => (detail::build_detail_page(&s), DETAIL_MAX_WIDTH),
        Page::PersonWorks(person) => (detail::build_person_works_page(&s, person), BROWSE_MAX_WIDTH),
    };

    let bottom_clearance = if matches!(s.page, Page::Tab(_)) {
        if s.lib_bulk_mode && matches!(s.page, Page::Tab(Tab::Library)) {
            152.0
        } else {
            100.0
        }
    } else {
        44.0
    };

    let has_modal_overlay = m.ui.blocks_body() || s.search_dropdown_open
        || s.shortcuts_modal_open
        || s.context_menu.is_some()
        || s.confirm_remove_local.is_some()
        || s.qc_modal_open
        || s.lib_sort_menu_open
        || s.lib_filter_dialog_open
        || s.update.modal_open;

    let raw_scrolled_body = scrollable(OverscrollTranslate::vertical(
        m.main_scroll.overscroll,
        content_frame(body, max_w, s.window_size.width, bottom_clearance),
    ))
    .id(Id::new("main_scroll"))
    .on_scroll(|vp| Message::PageScrolled {
        y: vp.absolute_offset().y,
        max_y: (vp.content_bounds().height - vp.bounds().height).max(0.0),
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let scrolled_body = SmoothScrollArea::vertical(
        "main_scroll",
        0.0,
        !has_modal_overlay,
        s.shift_held,
        raw_scrolled_body,
    );

    let [sr, sg, sb] = p.scrim_rgb;
    let top_scrim = container(Space::new().width(Length::Fill).height(Length::Fixed(76.0)))
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Gradient(
                Linear::new(Radians(std::f32::consts::PI))
                    .add_stop(0.0, Color::from_rgba(sr, sg, sb, p.scrim_top_alpha))
                    .add_stop(0.55, Color::from_rgba(sr, sg, sb, p.scrim_top_alpha * 0.48))
                    .add_stop(1.0, Color::TRANSPARENT)
                    .into(),
            )),
            ..Default::default()
        });

    let bottom_scrim = container(Space::new().width(Length::Fill).height(Length::Fixed(76.0)))
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Gradient(
                Linear::new(Radians(std::f32::consts::PI))
                    .add_stop(0.0, Color::TRANSPARENT)
                    .add_stop(0.52, Color::from_rgba(sr, sg, sb, p.scrim_bottom_alpha * 0.38))
                    .add_stop(1.0, Color::from_rgba(sr, sg, sb, p.scrim_bottom_alpha))
                    .into(),
            )),
            ..Default::default()
        });

    let mut bottom_col = iced::widget::column![].spacing(10).align_x(Alignment::Center);
    if s.update.show_banner() {
        if let Some(rel) = s.update.active_release() {
            let banner = container(
                row![
                    icon(Icon::Refresh, 14.0, p.accent),
                    text(format!("发现新版本 {}（{}）", rel.tag_name, rel.install_kind.label()))
                        .size(12.5)
                        .color(p.text_primary),
                    Space::new().width(6),
                    button(text("查看更新").size(12))
                        .on_press(Message::UpdateOpenModal)
                        .style(crate::theme::primary_cta_style(p, RADIUS_CAPSULE))
                        .padding([4, 12]),
                    button(icon(Icon::Close, 12.0, p.text_secondary))
                        .on_press(Message::UpdateDismissBanner)
                        .style(pill_button_style(p, false, RADIUS_CAPSULE))
                        .padding([4, 6]),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding([7, 14]),
            )
            .style(move |_| smoked_panel_style(p, RADIUS_CAPSULE));
            bottom_col = bottom_col.push(banner);
        }
    }
    if s.lib_bulk_mode && matches!(s.page, Page::Tab(Tab::Library)) {
        bottom_col = bottom_col.push(browse::build_bulk_action_bar(&s));
    }
    if let Some(msg) = s.toast.or(m.ui.toast.payload.as_deref()) {
        let frame = m.ui.toast.frame(s.toast.is_some());
        let p = p.faded(frame.progress);
        let snack = container(
            row![
                icon(Icon::Info, 14.0, p.accent),
                text(msg).size(13).color(p.text_primary),
                Space::new().width(10),
                button(text("关闭").size(12))
                    .on_press(Message::ClearToast)
                    .style(pill_button_style(p, false, RADIUS_CAPSULE))
                    .padding([4, 12]),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding([8, 16]),
        )
        .style(move |_| smoked_panel_style(p, RADIUS_CAPSULE));
        bottom_col = bottom_col.push(MotionSurface::new(snack)
            .translate(0.0, 10.0 * (1.0 - frame.progress))
            .interactive(frame.interactive).reveal(frame.progress));
    }

    let dock_layout = m.dock_layout(s.window_size, s.compact_dock);
    let retract = m.dock_retract.value.clamp(0.0, 1.0);
    if retract < 0.96 {
        bottom_col = bottom_col.push(dock::build(
            m,
            p,
            s.window_size,
            s.compact_dock,
            s.update.has_badge(),
        ));
    }

    let dock_sink_px = retract * 88.0;
    let bottom_pad = if retract < 0.96 {
        dock_layout.stage_bottom() - dock_sink_px
    } else {
        crate::dock::BOTTOM
    };
    let bottom_overlay = container(bottom_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::End)
        .padding(Padding {
            top: 0.0,
            right: 20.0,
            bottom: bottom_pad,
            left: 20.0,
        });

    let ambient = Shader::new(AmbientProgram {
        base_color: [p.canvas.r, p.canvas.g, p.canvas.b],
        glow_a: m.cur_glow_a,
        glow_b: m.cur_glow_b,
        intensity_a: if p.is_light { 0.28 } else { 0.22 },
        intensity_b: if p.is_light { 0.24 } else { 0.18 },
        preset: s.theme_preset,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let dome_layer = Shader::new(RealDomeProgram {
        active: m.dome_active,
        progress: m.dome_progress,
        direction: m.dome_direction,
        is_radial: m.dome_is_radial,
        origin: m.dome_origin,
        strength: 0.88,
        accent: [p.accent.r, p.accent.g, p.accent.b],
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let mut root_layers = stack![ambient];
    if matches!(s.page, Page::Detail) {
        root_layers = root_layers.push(detail::build_detail_backdrop(&s));
    }
    let top_retract = m.top_bar_retract.value.clamp(0.0, 1.0);
    let top_lift_px = top_retract * 68.0;
    let top_overlay: Element<'a, Message> = if top_retract < 0.96 {
        container(OverscrollTranslate::vertical(-top_lift_px, build_top_bar(&s)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Start)
            .into()
    } else {
        Space::new().width(0).height(0).into()
    };

    root_layers = root_layers
        .push(scrolled_body)
        .push(dome_layer)
        .push(top_scrim)
        .push(
            container(bottom_scrim)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Alignment::End),
        )
        .push(top_overlay)
        .push(bottom_overlay);

    // Floating shared poster flight (above the radial dome wave)
    if let Some(flight) = m.active_flight() {
        let rect = flight.current_rect();
        let lift = flight.bell_lift();
        let radius = match flight.source {
            PosterSource::Hero => RADIUS_CARD,
            _ => ARTWORK_RADIUS + (RADIUS_CARD - ARTWORK_RADIUS) * flight.eased(),
        };
        let art = detail::poster_art(
            &s,
            &flight.item_id,
            &flight.label,
            iced::Size::new(rect.w, rect.h),
            radius,
        );
        let flyer = container(art).style(move |_| iced::widget::container::Style {
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.30 * lift),
                width: 1.0,
                radius: radius.into(),
            },
            shadow: iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.40 * lift),
                offset: iced::Vector::new(0.0, 24.0 * lift),
                blur_radius: 18.0 + 26.0 * lift,
            },
            ..Default::default()
        });
        // Translate after layout so partially visible cards keep their full artwork size.
        root_layers = root_layers.push(float(flyer).translate(move |bounds, _| {
            iced::Vector::new(rect.x - bounds.x, rect.y - bounds.y)
        }));
    }

    // Floating overlays (live search dropdown, context menu, shortcuts, confirm dialog, Quick Connect)
    if s.search_dropdown_open || m.ui.search.mounted() {
        root_layers = root_layers.push(search_dropdown(
            s.search_input,
            s.search_history,
            s.search_results,
            s.search_loading,
            p,
            m.ui.search.frame(s.search_dropdown_open),
        ));
    }
    if let Some((item, pos)) = s.context_menu.or_else(|| m.ui.context.payload.as_ref().map(|(item, pos)| (item, *pos))) {
        root_layers = root_layers.push(context_menu(item, pos, s.window_size, p, m.ui.context.frame(s.context_menu.is_some())));
    }
    if s.shortcuts_modal_open || m.ui.shortcuts.mounted() {
        root_layers = root_layers.push(shortcuts_modal(p, m.ui.shortcuts.frame(s.shortcuts_modal_open)));
    }
    if let Some((_id, name)) = s.confirm_remove_local.or_else(|| m.ui.confirm.payload.as_ref().map(|(id, name)| (id.as_str(), name.as_str()))) {
        let msg_body = format!(
            "将移除「{name}」的索引记录，不会删除磁盘上的原始视频文件或服务器端观看记录。"
        );
        // Leaks nothing: static lifetime workaround not needed — build inline Owned text
        let _ = msg_body;
        root_layers = root_layers.push(confirm_dialog(
            "移除本地媒体库？",
            "仅移除 PEeK 中的索引记录，不会删除磁盘上的原始视频文件。",
            "确认移除",
            Message::ConfirmRemoveLocal,
            p,
            m.ui.confirm.frame(s.confirm_remove_local.is_some()),
        ));
    }
    if s.qc_modal_open || m.ui.quick_connect.mounted() {
        let visual = m.ui.quick_connect.payload.as_ref();
        root_layers = root_layers.push(quick_connect_dialog(
            visual.and_then(|v| v.code.as_deref()).or(s.qc_code),
            visual.map(|v| v.status.as_str()).unwrap_or(s.qc_status),
            visual.map(|v| v.busy).unwrap_or(s.qc_busy),
            p,
            m.ui.quick_connect.frame(s.qc_modal_open),
        ));
    }
    if s.lib_sort_menu_open || m.ui.sort.mounted() {
        root_layers = root_layers.push(library_sort_menu(s.lib_sort, p, m.ui.sort.frame(s.lib_sort_menu_open)));
    }
    if s.lib_filter_dialog_open || m.ui.filter.mounted() {
        root_layers = root_layers.push(library_filter_dialog(
            s.lib_filter_draft_kind,
            s.lib_filter_draft_status,
            s.lib_filter_draft_search,
            s.lib_filter_draft_year,
            s.lib_filter_year_error,
            p,
            m.ui.filter.frame(s.lib_filter_dialog_open),
        ));
    }
    if s.update.modal_open || m.ui.update.mounted() {
        root_layers = root_layers.push(update_dialog(s.update, s.settings, p, m.ui.update.frame(s.update.modal_open)));
    }
    if let Some((kind, bounds)) = m.ui.settings_menu.payload {
        root_layers = root_layers.push(settings_menu(kind, bounds, m.ui.settings_menu_index,
            s.settings, s.window_size, p, m.ui.settings_menu.frame(m.ui.settings_menu_is_open())));
    }

    if s.rounded_window {
        root_layers = root_layers.push(window_rim(p));
    }

    container(root_layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TopBarLayout {
    compact_brand: bool,
    back_w: f32,
    util_w: f32,
    center_w: f32,
    show_keycap: bool,
    true_center: bool,
}

impl TopBarLayout {
    fn compute(
        window_width: f32,
        can_go_back: bool,
        account_label_w: f32,
        desired_center_w: f32,
    ) -> Self {
        let inner_w = (window_width - 32.0).max(320.0);
        let compact_brand = can_go_back && window_width < 800.0;
        let back_w = if compact_brand { 68.0 } else { 80.0 };
        let brand_w = if compact_brand { 44.0 } else { 98.0 };
        let left_w: f32 = if can_go_back {
            back_w + 10.0 + brand_w
        } else {
            brand_w
        };
        let util_w = if window_width >= 920.0 {
            (account_label_w + 80.0).clamp(124.0, 216.0)
        } else if window_width >= 760.0 {
            (account_label_w + 80.0).clamp(112.0, 152.0)
        } else {
            (account_label_w + 80.0).clamp(96.0, 126.0)
        };
        let right_w = util_w + 8.0 + 108.0;
        let gap = 10.0;
        let max_centered_w = 2.0 * (inner_w * 0.5 - left_w.max(right_w) - gap);
        let free_slot_w = (inner_w - left_w - right_w - 2.0 * gap).max(110.0);
        let (true_center, center_w) = if max_centered_w >= 156.0 {
            (true, desired_center_w.min(max_centered_w).max(156.0))
        } else {
            (false, desired_center_w.min(free_slot_w).max(110.0))
        };
        let show_keycap = center_w >= 210.0;
        Self {
            compact_brand,
            back_w,
            util_w,
            center_w,
            show_keycap,
            true_center,
        }
    }
}

fn build_top_bar<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let top_opacity = (1.0 - s.motion.top_bar_retract.value).clamp(0.0, 1.0);
    let can_go_back = !matches!(s.page, Page::Tab(_));
    let signed_in = s.session.is_some();

    let account_label = s
        .session
        .map(|sess| format!("{} · {}", sess.user_name, sess.server.name))
        .unwrap_or_else(|| "未登录".into());
    let label_w: f32 = account_label
        .chars()
        .map(|c| {
            if c == '·' || c == ' ' {
                4.2
            } else if c.is_ascii() {
                6.2
            } else {
                12.0
            }
        })
        .sum();

    let is_scrolled_subpage = can_go_back && s.current_scroll_y > 110.0;
    let sub_title = if is_scrolled_subpage {
        match s.page {
            Page::Detail => s
                .detail_item
                .map(|i| truncate_title(&i.name, 26))
                .unwrap_or_else(|| "影片详情".into()),
            Page::PersonWorks(person) => truncate_title(&person.name, 24),
            Page::Search => "全局搜索".into(),
            _ => String::new(),
        }
    } else {
        String::new()
    };
    let desired_center_w = if is_scrolled_subpage {
        (sub_title.chars().count() as f32 * 11.5 + 48.0).clamp(140.0, 420.0)
    } else if s.window_size.width < 920.0 {
        220.0
    } else {
        318.0
    };
    let layout = TopBarLayout::compute(
        s.window_size.width,
        can_go_back,
        label_w,
        desired_center_w,
    );

    let brand_badge = crate::icons::brand_logo(30.0);
    let brand_content: Element<'a, Message> = if layout.compact_brand {
        brand_badge.into()
    } else {
        row![
            brand_badge,
            text("PEeK").size(16).font(FONT_DISPLAY).color(p.text_primary),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into()
    };
    let brand_pad = if layout.compact_brand {
        Padding {
            top: 4.0,
            right: 7.0,
            bottom: 4.0,
            left: 7.0,
        }
    } else {
        Padding {
            top: 4.0,
            right: 14.0,
            bottom: 4.0,
            left: 6.0,
        }
    };
    let brand = container(
        button(brand_content)
            .on_press(Message::SwitchTab(Tab::Home))
            .padding(brand_pad)
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            }),
    )
    .style(move |_| iced::widget::container::Style {
        background: Some(Background::Color(if p.is_light {
            Color::from_rgba(0.973, 0.965, 0.949, 0.56)
        } else {
            Color::from_rgba(p.canvas.r, p.canvas.g, p.canvas.b, 0.58)
        })),
        border: Border {
            color: p.tonal_border,
            width: 1.0,
            radius: 18.0.into(),
        },
        ..Default::default()
    });

    let mut left = row![].spacing(10).align_y(Alignment::Center);
    if can_go_back {
        left = left.push(glass_capsule_alpha(
            4,
            button(
                row![icon(Icon::Back, 14.0, p.text_primary), text("返回").size(12).color(p.text_primary)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::GoBack)
            .padding([8, if layout.compact_brand { 8 } else { 12 }])
            .style(dock_item_style(p, false))
            .into(),
            Length::Fixed(layout.back_w),
            40.0,
            p,
            0.30,
            top_opacity,
        ));
    }
    left = left.push(brand);

    // Subpage scrolled title pill (`PeekSubpageTopBar` parity!)
    let center_el: Element<'a, Message> = if is_scrolled_subpage {
        glass_capsule_alpha(
            1,
            text(sub_title)
                .size(13)
                .font(FONT_DISPLAY)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(p.text_primary)
                .into(),
            Length::Fixed(layout.center_w),
            40.0,
            p,
            0.30,
            top_opacity,
        )
    } else {
        let search_hint = if s.window_size.width < 920.0 {
            "搜索媒体或演员…"
        } else {
            "搜索影片、剧集或演员..."
        };
        // Single search box: the top-bar capsule itself becomes the live input while the
        // dropdown is open (the dropdown only lists results / recent searches).
        let search_content: Element<'a, Message> = if s.search_dropdown_open {
            let mut r = row![
                icon(Icon::Search, 14.0, p.text_muted),
                text_input(search_hint, s.search_input)
                    .id(SEARCH_INPUT_ID)
                    .on_input(Message::SearchInputChanged)
                    .on_submit(Message::SearchSubmit)
                    .size(12)
                    .padding([8, 0])
                    .width(Length::Fill)
                    .style(move |_, _| bare_input_style(p)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .padding([0, 12]);
            if layout.center_w >= 180.0 {
                r = r.push(keycap("Esc", p));
            }
            r.into()
        } else {
            // Closed: show the current query (if any) in place of the hint.
            let raw_label = if s.search_input.trim().is_empty() {
                search_hint
            } else {
                s.search_input
            };
            let label_budget = (layout.center_w - if layout.show_keycap { 92.0 } else { 44.0 }).max(60.0);
            let label = super::truncate_for_width(raw_label, label_budget, 12.0);
            let mut inner_row = row![
                icon(Icon::Search, 14.0, p.text_muted),
                text(label)
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(p.text_secondary),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if layout.show_keycap {
                inner_row = inner_row.push(Space::new().width(Length::Fill));
                inner_row = inner_row.push(keycap("Ctrl+F", p));
            }
            button(
                container(inner_row)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Alignment::Center)
                    .padding([0, 12]),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(0)
            .on_press(Message::ToggleSearchDropdown)
            .style(move |_, status| button::Style {
                background: Some(Background::Color(if matches!(status, button::Status::Hovered) {
                    p.tonal_surface
                } else {
                    Color::TRANSPARENT
                })),
                border: Border {
                    radius: 20.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
        };
        glass_capsule_alpha(
            1,
            search_content,
            Length::Fixed(layout.center_w),
            40.0,
            p,
            0.30,
            top_opacity,
        )
    };

    let drag_bg = mouse_area(Space::new().width(Length::Fill).height(Length::Fixed(40.0)))
        .on_press(Message::WindowDrag);

    let util_w = layout.util_w;
    let account_display = super::truncate_for_width(&account_label, (util_w - 82.0).max(28.0), 12.0);

    // Unified utility capsule: [Shortcuts medallion | Account status pill]
    let account_btn = button(
        container(
            row![
                container(Space::new().width(7).height(7)).style(move |_| {
                    iced::widget::container::Style {
                        background: Some(Background::Color(if signed_in {
                            p.success
                        } else {
                            p.warning
                        })),
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
                text(account_display).size(12).wrapping(iced::widget::text::Wrapping::None).color(p.text_primary),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .height(Length::Fixed(30.0))
        .padding([0, 8])
        .align_y(Alignment::Center),
    )
    .on_press(Message::SwitchTab(Tab::Settings))
    .padding(0)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        button::Style {
            background: Some(Background::Color(if hovered {
                if p.is_light {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.82)
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.16)
                }
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                color: if hovered {
                    if p.is_light {
                        Color::from_rgba(0.18, 0.20, 0.22, 0.14)
                    } else {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.22)
                    }
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 15.0.into(),
            },
            ..Default::default()
        }
    });
    let account_tip = tooltip(
        account_btn,
        container(
            text("账户与设置")
                .size(12)
                .font(FONT_DISPLAY)
                .color(p.text_primary),
        )
        .padding([5, 10]),
        tooltip::Position::Bottom,
    )
    .gap(10)
    .padding(0)
    .delay(Duration::from_millis(40))
    .style(move |_| smoked_panel_style(p, 10.0));

    let util_capsule = glass_capsule_alpha(
        2,
        row![
            top_medallion_btn(
                Icon::Keyboard,
                "快捷键一览",
                Message::OpenShortcutsModal,
                p,
                false,
            ),
            container(Space::new().width(Length::Fixed(1.0)).height(Length::Fixed(18.0)))
                .style(move |_| iced::widget::container::Style {
                    background: Some(Background::Color(p.tonal_border)),
                    ..Default::default()
                }),
            account_tip,
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .padding([0, 6])
        .into(),
        Length::Fixed(util_w),
        40.0,
        p,
        0.30,
        top_opacity,
    );

    let win_controls = glass_capsule_alpha(
        3,
        row![
            win_btn(Icon::Minimize, Message::WindowMinimize, p, false),
            win_btn(Icon::Maximize, Message::WindowToggleMaximize, p, false),
            win_btn(Icon::Close, Message::WindowClose, p, true),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .padding([0, 5])
        .into(),
        Length::Fixed(108.0),
        40.0,
        p,
        0.34,
        top_opacity,
    );

    let right = row![util_capsule, win_controls]
        .spacing(8)
        .align_y(Alignment::Center);

    let body_layer: Element<'a, Message> = if layout.true_center {
        let sides = row![left, Space::new().width(Length::Fill), right]
            .spacing(10)
            .align_y(Alignment::Center);
        stack![
            drag_bg,
            sides,
            container(center_el)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .width(Length::Fill)
        .into()
    } else {
        stack![
            drag_bg,
            row![
                left,
                Space::new().width(Length::Fill),
                center_el,
                Space::new().width(Length::Fill),
                right,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .width(Length::Fill)
        .into()
    };

    container(body_layer)
        .padding([7, 16])
        .width(Length::Fill)
        .into()
}

fn top_medallion_btn<'a>(
    kind: Icon,
    label: &'a str,
    msg: Message,
    p: PeekPalette,
    is_close: bool,
) -> Element<'a, Message> {
    let btn = hover_btn(
        button(
            container(icon(kind, 13.5, p.text_primary))
                .width(Length::Fixed(30.0))
                .height(Length::Fixed(30.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .on_press(msg)
        .padding(0)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            let (bg, border_color) = if hovered && is_close {
                (
                    Color { a: 0.24, ..p.danger },
                    Color { a: 0.65, ..p.danger },
                )
            } else if hovered {
                if p.is_light {
                    (
                        Color::from_rgba(1.0, 1.0, 1.0, 0.86),
                        Color::from_rgba(0.18, 0.20, 0.22, 0.16),
                    )
                } else {
                    (
                        Color::from_rgba(1.0, 1.0, 1.0, 0.19),
                        Color::from_rgba(1.0, 1.0, 1.0, 0.24),
                    )
                }
            } else if p.is_light {
                (
                    Color::from_rgba(1.0, 1.0, 1.0, 0.62),
                    Color::from_rgba(0.18, 0.20, 0.22, 0.18),
                )
            } else {
                (
                    Color::from_rgba(0.08, 0.10, 0.14, 0.46),
                    Color::from_rgba(1.0, 1.0, 1.0, 0.22),
                )
            };
            button::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: 15.0.into(),
                },
                ..Default::default()
            }
        }),
    );

    if label.is_empty() {
        btn.into()
    } else {
        tooltip(
            btn,
            container(
                text(label)
                    .size(12)
                    .font(FONT_DISPLAY)
                    .color(p.text_primary),
            )
            .padding([5, 10]),
            tooltip::Position::Bottom,
        )
        .gap(10)
        .padding(0)
        .delay(Duration::from_millis(40))
        .style(move |_| smoked_panel_style(p, 10.0))
        .into()
    }
}

pub fn win_btn(kind: Icon, msg: Message, p: PeekPalette, is_close: bool) -> Element<'static, Message> {
    let label = match kind {
        Icon::Minimize => "最小化",
        Icon::Maximize => "最大化 / 还原",
        Icon::Close => "关闭",
        _ => "",
    };
    top_medallion_btn(kind, label, msg, p, is_close)
}

struct AmbientProgram {
    base_color: [f32; 3],
    glow_a: [f32; 3],
    glow_b: [f32; 3],
    intensity_a: f32,
    intensity_b: f32,
    preset: AppThemePreset,
}

impl shader::Program<Message> for AmbientProgram {
    type State = ();
    type Primitive = AmbientBackdropPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        let mut ga = self.glow_a;
        let mut gb = self.glow_b;
        if self.preset == AppThemePreset::MorandiLightSage {
            // Keep light ambient wash airy & pastel against warm linen canvas
            for c in [&mut ga, &mut gb] {
                c[0] = (c[0] * 0.55 + 0.30).min(0.95);
                c[1] = (c[1] * 0.55 + 0.30).min(0.95);
                c[2] = (c[2] * 0.55 + 0.28).min(0.95);
            }
        }
        AmbientBackdropPrimitive {
            base_color: self.base_color,
            glow_a: [ga[0], ga[1], ga[2], self.intensity_a],
            glow_b: [gb[0], gb[1], gb[2], self.intensity_b],
            is_light: self.preset == AppThemePreset::MorandiLightSage,
        }
    }
}

struct RealDomeProgram {
    active: bool,
    progress: f32,
    direction: f32,
    is_radial: bool,
    origin: [f32; 2],
    strength: f32,
    accent: [f32; 3],
}

impl shader::Program<Message> for RealDomeProgram {
    type State = ();
    type Primitive = RealDomeTransitionPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: iced::mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        RealDomeTransitionPrimitive {
            active: self.active,
            progress: self.progress,
            direction: self.direction,
            is_radial: self.is_radial,
            origin: self.origin,
            strength: self.strength,
            accent: self.accent,
        }
    }
}

pub fn _unused_handle(_h: &Handle) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bar_layout_never_overlaps_and_keeps_true_center() {
        for width in [640.0_f32, 720.0, 800.0, 920.0, 1280.0, 1600.0] {
            for can_go_back in [false, true] {
                for label_w in [32.0_f32, 95.0, 180.0] {
                    let desired = if width < 920.0 { 220.0 } else { 318.0 };
                    let layout = TopBarLayout::compute(width, can_go_back, label_w, desired);
                    let inner_w = (width - 32.0).max(320.0);
                    let brand_w = if layout.compact_brand { 44.0 } else { 98.0 };
                    let left_w: f32 = if can_go_back {
                        layout.back_w + 10.0 + brand_w
                    } else {
                        brand_w
                    };
                    let right_w = layout.util_w + 8.0 + 108.0;
                    if layout.true_center {
                        let center_left = (inner_w - layout.center_w) * 0.5;
                        let center_right = center_left + layout.center_w;
                        assert!(
                            center_left >= left_w + 8.0,
                            "left overlap w={width} back={can_go_back} label={label_w}: {center_left} < {}",
                            left_w + 8.0
                        );
                        assert!(
                            center_right <= inner_w - right_w - 8.0,
                            "right overlap w={width} back={can_go_back} label={label_w}: {center_right} > {}",
                            inner_w - right_w - 8.0
                        );
                    } else {
                        assert!(
                            left_w + layout.center_w + right_w + 16.0 <= inner_w + 0.5,
                            "row overflow w={width} back={can_go_back} label={label_w}"
                        );
                    }
                    if (!can_go_back && width >= 720.0) || width >= 920.0 {
                        assert!(
                            layout.true_center,
                            "expected true_center at w={width} back={can_go_back} label={label_w}"
                        );
                    }
                }
            }
        }
    }
}
