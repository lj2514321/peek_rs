//! Root window shell: `AmbientBackdrop`, real `uBackdrop` top bar + floating 6-slot dock
//! (magnifying icons + `Ctrl+B` compact toggle), edge scrims, poster flight,
//! and floating modals (live search dropdown, context menu, `38px` confirm dialog, Quick Connect).

use std::time::Duration;

use iced::gradient::Linear;
use iced::widget::image::Handle;
use iced::widget::shader::{self, Shader};
use iced::widget::{
    button, container, float, row, scrollable, stack, text, tooltip, Id, Space,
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
    dock_item_style, pill_button_style, smoked_panel_style, PeekPalette, BROWSE_MAX_WIDTH,
    DETAIL_MAX_WIDTH, FONT_DISPLAY, OPERATE_MAX_WIDTH, RADIUS_CAPSULE, RADIUS_CARD,
};
use crate::views::cards::ARTWORK_RADIUS;
use crate::views::{browse, detail, dock, player, system, truncate_title, ViewState};
use crate::widgets::controls::{glass_capsule, keycap, window_rim};
use crate::widgets::dialogs::{
    confirm_dialog, context_menu, library_filter_dialog, library_sort_menu, quick_connect_dialog,
    search_dropdown, shortcuts_modal,
};
use crate::widgets::smooth_scroll::{OverscrollTranslate, SmoothScrollArea};

const TOP_STRIP_HEIGHT: f32 = 54.0;

pub(super) fn content_padding(window_width: f32, bottom: f32) -> Padding {
    let side = if window_width < 720.0 { 20.0 } else { 32.0 };
    Padding {
        top: TOP_STRIP_HEIGHT + 14.0,
        right: side,
        bottom,
        left: side,
    }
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

    let has_modal_overlay = s.search_dropdown_open
        || s.shortcuts_modal_open
        || s.context_menu.is_some()
        || s.confirm_remove_local.is_some()
        || s.qc_modal_open
        || s.lib_sort_menu_open
        || s.lib_filter_dialog_open;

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
    if s.lib_bulk_mode && matches!(s.page, Page::Tab(Tab::Library)) {
        bottom_col = bottom_col.push(browse::build_bulk_action_bar(&s));
    }
    if let Some(msg) = s.toast {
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
        bottom_col = bottom_col.push(snack);
    }

    let dock_layout = m.dock_layout(s.window_size, s.compact_dock);
    let retract = m.dock_retract.value.clamp(0.0, 1.0);
    if retract < 0.96 {
        bottom_col = bottom_col.push(dock::build(m, p, s.window_size, s.compact_dock));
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
        .push(
            container(build_top_bar(&s))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Alignment::Start),
        )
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
    if s.search_dropdown_open {
        root_layers = root_layers.push(search_dropdown(
            s.search_input,
            s.search_history,
            s.search_results,
            s.search_loading,
            p,
        ));
    }
    if let Some((item, pos)) = s.context_menu {
        root_layers = root_layers.push(context_menu(item, pos, s.window_size, p));
    }
    if s.shortcuts_modal_open {
        root_layers = root_layers.push(shortcuts_modal(p));
    }
    if let Some((_id, name)) = s.confirm_remove_local {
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
        ));
    }
    if s.qc_modal_open {
        root_layers = root_layers.push(quick_connect_dialog(
            s.qc_code,
            s.qc_status,
            s.qc_busy,
            p,
        ));
    }
    if s.lib_sort_menu_open {
        root_layers = root_layers.push(library_sort_menu(s.lib_sort, p));
    }
    if s.lib_filter_dialog_open {
        root_layers = root_layers.push(library_filter_dialog(
            s.lib_filter_draft_kind,
            s.lib_filter_draft_status,
            s.lib_filter_draft_search,
            s.lib_filter_draft_year,
            s.lib_filter_year_error,
            p,
        ));
    }

    if s.rounded_window {
        root_layers = root_layers.push(window_rim(p));
    }

    container(root_layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn build_top_bar<'a>(s: &ViewState<'a>) -> Element<'a, Message> {
    let p = s.palette;
    let can_go_back = !matches!(s.page, Page::Tab(_));
    let signed_in = s.session.is_some();

    let brand = container(
        button(
            row![
                container(icon(Icon::Play, 13.0, p.on_accent))
                    .width(Length::Fixed(28.0))
                    .height(Length::Fixed(28.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(p.accent)),
                        border: Border {
                            radius: 9.0.into(),
                            ..Default::default()
                        },
                        shadow: iced::Shadow {
                            color: Color { a: 0.24, ..p.accent },
                            offset: iced::Vector::new(0.0, 3.0),
                            blur_radius: 10.0,
                        },
                        ..Default::default()
                    }),
                text("PEeK").size(16).font(FONT_DISPLAY).color(p.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press(Message::SwitchTab(Tab::Home))
        .padding(Padding {
            top: 4.0,
            right: 15.0,
            bottom: 4.0,
            left: 8.0,
        })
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
        left = left.push(glass_capsule(
            4,
            button(
                row![icon(Icon::Back, 14.0, p.text_primary), text("返回").size(12).color(p.text_primary)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::GoBack)
            .padding([8, 12])
            .style(dock_item_style(p, false))
            .into(),
            Length::Fixed(80.0),
            40.0,
            p,
            0.30,
        ));
    }
    left = left.push(brand);

    // Subpage scrolled title pill (`PeekSubpageTopBar` parity!)
    let center_el: Element<'a, Message> = if can_go_back && s.current_scroll_y > 110.0 {
        let sub_title = match s.page {
            Page::Detail => s
                .detail_item
                .map(|i| truncate_title(&i.name, 26))
                .unwrap_or_else(|| "影片详情".into()),
            Page::PersonWorks(person) => truncate_title(&person.name, 24),
            Page::Search => "全局搜索".into(),
            _ => String::new(),
        };
        let w = (sub_title.chars().count() as f32 * 11.5 + 48.0).clamp(140.0, 420.0);
        glass_capsule(
            1,
            text(sub_title).size(13).font(FONT_DISPLAY).color(p.text_primary).into(),
            Length::Fixed(w),
            40.0,
            p,
            0.30,
        )
    } else {
        let search_w = if s.window_size.width < 920.0 { 220.0 } else { 318.0 };
        glass_capsule(
            1,
            button(
                container(
                    row![
                        icon(Icon::Search, 14.0, p.text_muted),
                        text("搜索影片、剧集或演员...").size(12).color(p.text_secondary),
                        Space::new().width(Length::Fill),
                        keycap("Ctrl+F", p),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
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
            .into(),
            Length::Fixed(search_w),
            40.0,
            p,
            0.30,
        )
    };

    let drag_l = button(Space::new().width(Length::Fill).height(Length::Fixed(40.0)))
        .on_press(Message::WindowDrag)
        .width(Length::Fill)
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        });
    let drag_r = button(Space::new().width(Length::Fill).height(Length::Fixed(40.0)))
        .on_press(Message::WindowDrag)
        .width(Length::Fill)
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        });

    let account_label = s
        .session
        .map(|sess| format!("{} · {}", sess.user_name, sess.server.name))
        .unwrap_or_else(|| "未登录".into());
    let account_display = truncate_title(&account_label, 16);
    let util_w = (account_display.chars().count() as f32 * 7.2 + 96.0).clamp(142.0, 240.0);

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
                text(account_display).size(12).color(p.text_primary),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .height(Length::Fixed(30.0))
        .padding([0, 10])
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

    let util_capsule = glass_capsule(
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
    );

    let win_controls = glass_capsule(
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
    );

    let right = row![util_capsule, win_controls]
        .spacing(8)
        .align_y(Alignment::Center);

    container(
        row![left, drag_l, center_el, drag_r, right]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding([7, 16]),
    )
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
    let btn = button(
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
    });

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
