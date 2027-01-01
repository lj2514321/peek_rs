//! Modularized PEeK views (`M3 Morandi Light Sage` default + dark Morandi companions).

pub mod browse;
pub mod cards;
pub mod detail;
mod dock;
pub mod player;
pub mod shell;
pub mod system;

use std::collections::{HashMap, HashSet};

use iced::widget::image::Handle;
use iced::Element;
use peek_domain::{
    AppThemePreset, AuthenticatedServer, DiscoveredServer, LocalMediaLibrary, MediaChapter,
    MediaItem, MediaLibraryKindFilter, MediaLibrarySort, MediaLibraryStatusFilter, PlaybackMethod,
    PlaybackSettings, ServerProfile,
};
use peek_mpv::{FrameSnapshot, TrackInfo};

use crate::gpu_backend::BackendChoice;
use crate::messages::{LibraryShelf, Message, Page, PlayerPopover, SettingsSection};
use crate::motion::MotionState;
use crate::theme::PeekPalette;

pub struct ViewState<'a> {
    pub palette: PeekPalette,
    pub rounded_window: bool,
    pub window_size: iced::Size,
    pub compact_dock: bool,
    pub page: &'a Page,
    pub session: Option<&'a AuthenticatedServer>,
    pub saved_servers: &'a [ServerProfile],
    pub settings: &'a PlaybackSettings,
    pub settings_section: SettingsSection,
    pub settings_storage_advanced: bool,
    pub settings_updates_advanced: bool,
    pub backend: &'a BackendChoice,
    pub cache_count: usize,
    pub toast: Option<&'a str>,

    // Shell overlays
    pub search_dropdown_open: bool,
    pub shortcuts_modal_open: bool,
    pub context_menu: Option<(&'a MediaItem, [f32; 2])>,
    pub confirm_remove_local: Option<(&'a str, &'a str)>,
    pub qc_modal_open: bool,
    pub qc_code: Option<&'a str>,
    pub qc_status: &'a str,
    pub qc_busy: bool,

    // Auth inputs
    pub server_url_input: &'a str,
    pub discovered: Option<&'a DiscoveredServer>,
    pub username_input: &'a str,
    pub password_input: &'a str,
    pub auth_error: Option<&'a str>,
    pub auth_busy: bool,

    // Home
    pub home_loading: bool,
    pub daily: &'a crate::recommendations::DailyPicks,
    pub resume_items: &'a [MediaItem],
    pub home_shelves: &'a [LibraryShelf],
    pub library_views: &'a [MediaItem],

    // Library
    pub lib_parent_id: Option<&'a str>,
    pub lib_path: &'a [MediaItem],
    pub lib_sort: MediaLibrarySort,
    pub lib_kind: MediaLibraryKindFilter,
    pub lib_status: MediaLibraryStatusFilter,
    pub lib_bulk_mode: bool,
    pub lib_selected: &'a HashSet<String>,
    pub lib_year: &'a str,
    pub lib_search: &'a str,
    pub lib_items: &'a [MediaItem],
    pub lib_total: usize,
    pub lib_loading: bool,
    pub lib_sort_menu_open: bool,
    pub lib_filter_dialog_open: bool,
    pub lib_filter_draft_kind: MediaLibraryKindFilter,
    pub lib_filter_draft_status: MediaLibraryStatusFilter,
    pub lib_filter_draft_year: &'a str,
    pub lib_filter_draft_search: &'a str,
    pub lib_filter_year_error: Option<&'a str>,

    // Search
    pub search_input: &'a str,
    pub search_history: &'a [String],
    pub search_results: &'a [MediaItem],
    pub search_loading: bool,

    // Favorites
    pub favorites: &'a [MediaItem],
    pub favorites_loading: bool,
    pub has_undo_unfav: bool,

    // Actors
    pub actors: &'a [MediaItem],
    pub actors_total: usize,
    pub actors_loading: bool,
    pub person_works: &'a [MediaItem],

    // Detail + Similar
    pub detail_item: Option<&'a MediaItem>,
    pub detail_seasons: &'a [MediaItem],
    pub detail_episodes: &'a [MediaItem],
    pub detail_similar: &'a [MediaItem],
    pub detail_selected_season: Option<&'a str>,
    pub detail_selected_source: Option<&'a str>,
    pub detail_overview_expanded: bool,
    pub detail_loading: bool,

    // Local library
    pub local_libraries: &'a [LocalMediaLibrary],
    pub local_draft: &'a crate::local_library::LibraryDraft,
    pub local_active_root: Option<&'a LocalMediaLibrary>,
    pub local_current_dir: Option<&'a str>,
    pub local_entries: &'a [MediaItem],
    pub local_error: Option<&'a str>,
    pub local_strm_preview: Option<&'a str>,

    // Images
    pub images: &'a HashMap<String, Handle>,

    // Immersive Page::Player state
    pub active_title: Option<&'a str>,
    pub active_item_id: Option<&'a str>,
    pub player_paused: bool,
    pub player_pos_ms: u64,
    pub player_dur_ms: u64,
    pub player_seek_preview_ms: Option<u64>,
    /// Timestamp under the pointer on the timeline (drives the hover bubble).
    pub player_hover_ms: Option<u64>,
    pub player_volume: f64,
    pub player_muted: bool,
    pub player_speed: f64,
    pub player_show_diag: bool,
    pub player_diag_text: &'a str,
    pub player_tracks: &'a [TrackInfo],
    pub player_chapters: &'a [MediaChapter],
    /// Demuxer buffer head (ms) drawn as the secondary timeline track.
    pub player_buffered_ms: u64,
    /// Delivery method of the active plan (drives the top-bar method / local badge).
    pub player_method: Option<PlaybackMethod>,
    pub player_popover: PlayerPopover,
    pub player_fullscreen: bool,
    /// Eased HUD progress `0..1` plus the slide travel still owed by the top bar.
    pub player_hud_t: f32,
    pub player_hud_slide: f32,
    pub player_loading_stage: Option<&'a str>,
    pub player_error: Option<&'a str>,
    pub player_episodes: &'a [MediaItem],
    pub video_frame: &'a FrameSnapshot,
    pub theme_preset: AppThemePreset,

    // Motion & Hero
    pub motion: &'a MotionState,
    pub current_scroll_y: f32,
    pub hero_index: usize,
    pub poster_accent: Option<[f32; 3]>,
    pub rail_offsets: &'a HashMap<&'static str, f32>,
    pub rail_max_extents: &'a HashMap<&'static str, f32>,
    pub shift_held: bool,
    pub update: &'a crate::updater::UpdateState,
}

pub fn build_app<'a>(s: ViewState<'a>) -> Element<'a, Message> {
    shell::build_app(s)
}

pub fn format_ms(ms: u64) -> String {
    let total_sec = ms / 1000;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn truncate_title(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// CJK-aware approximate pixel-width truncation so single-line card titles never wrap or clip mid-glyph.
pub fn truncate_for_width(s: &str, max_px: f32, font_size: f32) -> String {
    let char_width = |c: char| -> f32 {
        if c >= '\u{2E80}' {
            1.02 * font_size
        } else if matches!(
            c,
            'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | ' '
        ) {
            0.34 * font_size
        } else if matches!(c, 'W' | 'M' | 'Q' | 'G' | 'O' | '@' | '%') {
            0.78 * font_size
        } else if c.is_ascii_uppercase() {
            0.66 * font_size
        } else {
            0.54 * font_size
        }
    };
    let total: f32 = s.chars().map(char_width).sum();
    if total <= max_px {
        return s.to_string();
    }
    let budget = (max_px - 0.95 * font_size).max(font_size);
    let mut acc = 0.0;
    let mut out = String::new();
    for ch in s.chars() {
        let w = char_width(ch);
        if acc + w > budget {
            break;
        }
        acc += w;
        out.push(ch);
    }
    let trimmed = out.trim_end();
    format!("{trimmed}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::PosterSource;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
    use iced::advanced::Clipboard;
    use iced::{Event, Point, Rectangle, Size};
    use peek_domain::MediaItemKind;

    struct DummyClipboard;
    impl Clipboard for DummyClipboard {
        fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
            None
        }
        fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
    }

    pub(super) fn test_renderer() -> iced::Renderer {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(iced::Renderer::new(iced::Font::DEFAULT, 16.0.into(), Some("tiny-skia")))
            .expect("tiny-skia renderer")
    }

    #[test]
    fn dock_clicks_and_drag_targets_match_even_while_magnified() {
        let renderer = test_renderer();
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        for (width, compact) in [(1280.0, false), (1280.0, true), (800.0, false)] {
            let window = Size::new(width, 720.0);
            let mut motion = MotionState::new([0.0; 3], [0.0; 3]);
            for hovered in 0..crate::dock::COUNT {
                for (i, spring) in motion.dock_zoom.iter_mut().enumerate() {
                    spring.value = match i.abs_diff(hovered) {
                        0 => 1.0,
                        1 => 0.5,
                        _ => 0.0,
                    };
                }
                let geometry = motion.dock_layout(window, compact);
                let mut dock = dock::build(&motion, palette, window, compact, false);
                let mut tree = Tree::new(dock.as_widget());
                let node = dock.as_widget_mut().layout(
                    &mut tree, &renderer, &Limits::new(Size::ZERO, window),
                );
                let layout = iced::advanced::Layout::new(&node);
                assert_eq!(layout.bounds().size(), geometry.bounds.size());
                for (i, (tab, _, _)) in crate::dock::ITEMS.into_iter().enumerate() {
                    let x = geometry.centers[i];
                    let y = if i == hovered {
                        // Also verify the protruding upper rim of the magnified medallion stays clickable.
                        geometry.bounds.height * 0.5 - geometry.widths[hovered] * 0.5 + 2.0
                    } else {
                        geometry.bounds.height * 0.5
                    };
                    let pos = Point::new(x, y);
                    assert_eq!(geometry.slot_at(x + geometry.bounds.x), i as f32);
                    let mut messages = Vec::new();
                    for event in [
                        iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
                        iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
                    ] {
                        let mut shell = iced::advanced::Shell::new(&mut messages);
                        dock.as_widget_mut().update(
                            &mut tree, &Event::Mouse(event), layout,
                            iced::mouse::Cursor::Available(pos), &renderer, &mut DummyClipboard,
                            &mut shell, &layout.bounds(),
                        );
                    }
                    assert!(
                        matches!(messages.as_slice(), [Message::SwitchTab(t)] if *t == tab),
                        "expected {tab:?} at {pos:?}, got {messages:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn poster_grid_centers_the_block_and_keeps_partial_rows_aligned() {
        let renderer = test_renderer();
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let items = vec![MediaItem::default(); 11];
        let images = HashMap::new();
        let selected = HashSet::new();
        let motion = MotionState::new([0.0; 3], [0.0; 3]);

        // Available content width, target card width, and item count.
        for (width, target_w, count) in [
            (656.0, 168.0, 11),
            (720.0, 168.0, 11),
            (1216.0, 168.0, 11),
            (1440.0, 132.0, 11),
            (1856.0, 168.0, 11),
            (1856.0, 216.0, 11),
            (2200.0, 260.0, 11),
            (1216.0, 116.0, 5),
            (1216.0, 168.0, 2),
            (1216.0, 168.0, 1),
        ] {
            let layout = cards::GridLayout::compute(width, target_w);
            let cols = layout.cols;
            let mut grid = cards::poster_grid(
                &items[..count],
                &images,
                &motion,
                None,
                palette,
                width,
                target_w,
                false,
                &selected,
            );
            let mut tree = Tree::new(grid.as_widget());
            let node = grid.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(width, f32::INFINITY)),
            );
            let block = iced::advanced::Layout::new(&node).children().next().unwrap();
            let row_left = block.bounds().x;
            let cards_bounds: Vec<_> = block
                .children()
                .flat_map(|r| r.children().map(|card| card.bounds()))
                .collect();
            assert_eq!(cards_bounds.len(), count);
            let first = cards_bounds[0];
            assert!((first.x - row_left).abs() < 0.01, "width {width}, target {target_w}");
            if count >= cols {
                let last = cards_bounds[cols - 1];
                assert_eq!(last.y, first.y);
                let span = (last.x + last.width) - first.x;
                assert!(
                    width - span < cols as f32 + 0.5,
                    "expected edge-to-edge fill: width={width}, span={span}, cols={cols}"
                );
                let right = width - (last.x + last.width);
                assert!(
                    (first.x - right).abs() < cols as f32 * 0.6 + 0.5,
                    "expected symmetric remainder: left={}, right={right}, width={width}",
                    first.x
                );
            }
            for (i, card) in cards_bounds.iter().enumerate() {
                let col_idx = i % cols;
                assert!(
                    (card.x - cards_bounds[col_idx].x).abs() < 0.01,
                    "row alignment drift at item {i}, col {col_idx}"
                );
                if i >= cols {
                    assert!(card.y > cards_bounds[i - cols].y);
                }
            }
        }
    }

    #[test]
    fn step_card_width_changes_column_count_monotonically() {
        use peek_domain::{CARD_WIDTH_DEFAULT, CARD_WIDTH_MAX, CARD_WIDTH_MIN};
        let avail_w = 1856.0;
        let cur = cards::GridLayout::compute(avail_w, CARD_WIDTH_DEFAULT);
        let bigger_w = cards::step_card_width(avail_w, CARD_WIDTH_DEFAULT, 1);
        let bigger = cards::GridLayout::compute(avail_w, bigger_w);
        assert!(bigger_w > CARD_WIDTH_DEFAULT);
        assert!(bigger.cols < cur.cols);

        let smaller_w = cards::step_card_width(avail_w, CARD_WIDTH_DEFAULT, -1);
        let smaller = cards::GridLayout::compute(avail_w, smaller_w);
        assert!(smaller_w < CARD_WIDTH_DEFAULT);
        assert!(smaller.cols > cur.cols);

        // Bounds stay clamped at extremes.
        assert_eq!(cards::step_card_width(avail_w, CARD_WIDTH_MAX, 1), CARD_WIDTH_MAX);
        assert_eq!(cards::step_card_width(avail_w, CARD_WIDTH_MIN, -1), CARD_WIDTH_MIN);
    }

    #[test]
    fn whole_card_clicks_anchor_only_the_artwork_and_cancel_outside() {
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let item = MediaItem {
            id: "card-1".into(),
            name: "Test".into(),
            kind: MediaItemKind::Movie,
            ..Default::default()
        };
        let renderer = test_renderer();
        let images = HashMap::new();
        let source = PosterSource::Rail("rail_shelf_0");
        let mut element = cards::poster_card(
            &item,
            &images,
            None,
            None,
            source,
            palette,
            158.0,
            false,
            false,
        );
        let mut tree = Tree::new(element.as_widget());
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(300.0, 400.0)),
        );
        let layout = iced::advanced::Layout::new(&node);
        let card_bounds = layout.bounds();
        // mouse_area -> stack -> base_card(btn) -> body(column) -> artwork
        let artwork_bounds = layout
            .children()
            .next()
            .unwrap()
            .children()
            .next()
            .unwrap()
            .children()
            .next()
            .unwrap()
            .bounds();

        let click_point = Point::new(card_bounds.x + 20.0, card_bounds.y + card_bounds.height - 6.0);
        let mut msgs = Vec::new();
        let mut shell = iced::advanced::Shell::new(&mut msgs);
        let mut clipboard = DummyClipboard;
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            element.as_widget_mut().update(
                &mut tree,
                &ev,
                layout,
                iced::mouse::Cursor::Available(click_point),
                &renderer,
                &mut clipboard,
                &mut shell,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert_eq!(msgs.len(), 2);
        assert!(matches!(&msgs[0], Message::CardPressed(Some(id)) if id == "card-1"));
        match &msgs[1] {
            Message::OpenDetail(_, Some(anchor)) => {
                assert_eq!(anchor.source, PosterSource::Rail("rail_shelf_0"));
                assert_eq!(anchor.size, artwork_bounds.size());
                assert!((anchor.offset.y - (click_point.y - artwork_bounds.y)).abs() < 0.01);
            }
            other => panic!("unexpected message: {other:?}"),
        }
    }

    #[test]
    fn truncate_for_width_handles_cjk_and_ascii_single_line() {
        let short = truncate_for_width("星际穿越", 156.0, 13.0);
        assert_eq!(short, "星际穿越");

        let long_cjk = truncate_for_width("这是一段非常非常长的中文电影片名测试", 156.0, 13.0);
        assert!(long_cjk.ends_with('…'));
        assert!(long_cjk.chars().count() <= 13);

        let long_ascii = truncate_for_width("The.Very.Long.International.Movie.Title.2026", 156.0, 13.0);
        assert!(long_ascii.ends_with('…'));
        assert!(long_ascii.len() < 30);

        let mixed = truncate_for_width("Dune 沙丘：第二部 特别加长典藏版", 156.0, 13.0);
        assert!(mixed.ends_with('…'));
    }

    #[test]
    fn poster_card_quick_play_clicks_trigger_play_without_opening_detail() {
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let movie = MediaItem {
            id: "movie-qp".into(),
            name: "Quick Play Film".into(),
            kind: MediaItemKind::Movie,
            ..Default::default()
        };
        let renderer = test_renderer();
        let images = HashMap::new();
        let card_w = 158.0_f32;
        let poster_h = (card_w / 0.62).round();

        // 1. Clicking bottom-right circular quick-play button on hovered movie emits ONLY TriggerPlayPlaceholder.
        let mut el = cards::poster_card(
            &movie,
            &images,
            Some("movie-qp"),
            None,
            PosterSource::Grid,
            palette,
            card_w,
            false,
            false,
        );
        let mut tree = Tree::new(el.as_widget());
        let node = el.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(300.0, 400.0)),
        );
        let layout = iced::advanced::Layout::new(&node);
        let qp_center = Point::new(5.0 + card_w - 46.0 + 18.0, 5.0 + poster_h - 48.0 + 18.0);
        let mut msgs = Vec::new();
        let mut clipboard = DummyClipboard;
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell = iced::advanced::Shell::new(&mut msgs);
            el.as_widget_mut().update(
                &mut tree,
                &ev,
                layout,
                iced::mouse::Cursor::Available(qp_center),
                &renderer,
                &mut clipboard,
                &mut shell,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            matches!(
                msgs.as_slice(),
                [Message::CardPressed(Some(pid)), Message::TriggerPlayPlaceholder(it)]
                    if pid == "movie-qp" && it.id == "movie-qp"
            ),
            "expected [CardPressed, TriggerPlayPlaceholder], got {msgs:?}"
        );

        // 2. Clicking upper artwork outside quick-play still emits OpenDetail with exact anchor.
        let art_pt = Point::new(40.0, 40.0);
        let mut msgs2 = Vec::new();
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell2 = iced::advanced::Shell::new(&mut msgs2);
            el.as_widget_mut().update(
                &mut tree,
                &ev,
                layout,
                iced::mouse::Cursor::Available(art_pt),
                &renderer,
                &mut clipboard,
                &mut shell2,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            matches!(
                msgs2.as_slice(),
                [Message::CardPressed(Some(pid)), Message::OpenDetail(it, Some(_))]
                    if pid == "movie-qp" && it.id == "movie-qp"
            ),
            "expected [CardPressed, OpenDetail with anchor], got {msgs2:?}"
        );

        // 3. Hovering a Person or bulk-mode card does not show quick-play.
        let person = MediaItem {
            id: "person-1".into(),
            name: "Actor Name".into(),
            kind: MediaItemKind::Person,
            ..Default::default()
        };
        let mut p_el = cards::poster_card(
            &person,
            &images,
            Some("person-1"),
            None,
            PosterSource::Grid,
            palette,
            card_w,
            false,
            false,
        );
        let mut p_tree = Tree::new(p_el.as_widget());
        let p_node = p_el.as_widget_mut().layout(
            &mut p_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(300.0, 400.0)),
        );
        let p_layout = iced::advanced::Layout::new(&p_node);
        let p_pt = Point::new(5.0 + card_w - 46.0 + 18.0, 5.0 + card_w - 48.0 + 18.0);
        let mut msgs3 = Vec::new();
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell3 = iced::advanced::Shell::new(&mut msgs3);
            p_el.as_widget_mut().update(
                &mut p_tree,
                &ev,
                p_layout,
                iced::mouse::Cursor::Available(p_pt),
                &renderer,
                &mut clipboard,
                &mut shell3,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            matches!(
                msgs3.as_slice(),
                [Message::CardPressed(Some(pid)), Message::OpenPersonWorks(it)]
                    if pid == "person-1" && it.id == "person-1"
            ),
            "person card should open works, got {msgs3:?}"
        );
    }

    #[test]
    fn morandi_placeholder_gradient_is_deterministic_per_title() {
        let light = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let dark = PeekPalette::for_preset(AppThemePreset::ChampagneCinema);
        assert_eq!(cards::placeholder_palette_index("Alpha"), cards::placeholder_palette_index("Alpha"));
        assert!(cards::placeholder_palette_index("Alpha") < 6);
        assert!(cards::placeholder_palette_index("中文片名") < 6);
        let _ = cards::placeholder_box(158.0, 255.0, "Alpha", light);
        let _ = cards::placeholder_box(158.0, 255.0, "Alpha", dark);
    }

    #[test]
    fn floating_rail_arrows_hide_at_rest_and_only_show_valid_directions_on_hover() {
        let palette = PeekPalette::for_preset(AppThemePreset::MorandiLightSage);
        let renderer = test_renderer();
        let images = HashMap::new();
        let items: Vec<MediaItem> = (0..10)
            .map(|i| MediaItem {
                id: format!("m-{i}"),
                name: format!("Film {i}"),
                kind: MediaItemKind::Movie,
                ..Default::default()
            })
            .collect();

        // 1. At rest (hover alpha == 0.0): no floating arrow intercepts edge clicks.
        let rest_motion = MotionState::new([0.0; 3], [0.0; 3]);
        let mut rest_el = cards::section_rail(
            "rail_resume",
            "继续观看",
            &items,
            &images,
            &rest_motion,
            None,
            palette,
            960.0,
            158.0,
            0.0,
            Some(900.0),
            false,
        );
        let mut rest_tree = Tree::new(rest_el.as_widget());
        let rest_node = rest_el.as_widget_mut().layout(
            &mut rest_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(960.0, 400.0)),
        );
        let rest_layout = iced::advanced::Layout::new(&rest_node);
        let rail_bounds = rest_layout.children().nth(1).unwrap().bounds();
        // Right floating button center would be (right - 29, top + 142).
        let right_pt = Point::new(rail_bounds.x + rail_bounds.width - 29.0, rail_bounds.y + 142.0);
        let mut msgs_rest = Vec::new();
        let mut clipboard = DummyClipboard;
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell = iced::advanced::Shell::new(&mut msgs_rest);
            rest_el.as_widget_mut().update(
                &mut rest_tree,
                &ev,
                rest_layout,
                iced::mouse::Cursor::Available(right_pt),
                &renderer,
                &mut clipboard,
                &mut shell,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            !msgs_rest.iter().any(|m| matches!(m, Message::RailScroll { .. })),
            "arrows must not mount when rail is not hovered: {msgs_rest:?}"
        );

        // 2. Hovered at scroll_x = 0: clicking right floating glass arrow emits RailScroll, NOT OpenDetail.
        let mut hov_motion = MotionState::new([0.0; 3], [0.0; 3]);
        hov_motion.rail_hover_alpha.insert(
            "rail_resume",
            crate::motion::SpringAxis::new(1.0, 20.0, 0.95),
        );
        let mut hov_el = cards::section_rail(
            "rail_resume",
            "继续观看",
            &items,
            &images,
            &hov_motion,
            None,
            palette,
            960.0,
            158.0,
            0.0,
            Some(900.0),
            false,
        );
        let mut hov_tree = Tree::new(hov_el.as_widget());
        let hov_node = hov_el.as_widget_mut().layout(
            &mut hov_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(960.0, 400.0)),
        );
        let hov_layout = iced::advanced::Layout::new(&hov_node);
        let h_bounds = hov_layout.children().nth(1).unwrap().bounds();
        let right_pt = Point::new(h_bounds.x + h_bounds.width - 29.0, h_bounds.y + 142.0);
        let mut msgs_hov = Vec::new();
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell = iced::advanced::Shell::new(&mut msgs_hov);
            hov_el.as_widget_mut().update(
                &mut hov_tree,
                &ev,
                hov_layout,
                iced::mouse::Cursor::Available(right_pt),
                &renderer,
                &mut clipboard,
                &mut shell,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            msgs_hov.iter().any(|m| matches!(m, Message::RailScroll { rail_id: "rail_resume", delta_x } if *delta_x > 0.0)),
            "expected forward RailScroll, got {msgs_hov:?}"
        );
        assert!(
            !msgs_hov.iter().any(|m| matches!(m, Message::OpenDetail(_, _))),
            "floating arrow click must not open underlying card: {msgs_hov:?}"
        );

        // 3. At start (scroll_x == 0), left arrow must NOT intercept clicks.
        let left_pt = Point::new(h_bounds.x + 29.0, h_bounds.y + 142.0);
        let mut msgs_left = Vec::new();
        for ev in [
            Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        ] {
            let mut shell = iced::advanced::Shell::new(&mut msgs_left);
            hov_el.as_widget_mut().update(
                &mut hov_tree,
                &ev,
                hov_layout,
                iced::mouse::Cursor::Available(left_pt),
                &renderer,
                &mut clipboard,
                &mut shell,
                &Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0)),
            );
        }
        assert!(
            !msgs_left.iter().any(|m| matches!(m, Message::RailScroll { .. })),
            "left arrow must be hidden at scroll_x=0: {msgs_left:?}"
        );
    }
}
