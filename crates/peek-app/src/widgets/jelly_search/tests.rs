use super::*;
use std::time::Duration;

use iced::advanced::renderer::Headless;
use iced::widget::{button, text, text_input};

#[test]
fn focus_has_two_rebounds_and_settles_within_eight_hundred_ms() {
    let mut state = JellyState::default();
    state.retarget(false, true);
    let start = Instant::now();
    state.last_tick = Some(start);
    let mut above = false;
    let mut peaks = 0;
    let mut max_height = 40.0_f32;
    let bounds = Rectangle::new(Point::new(400.0, 7.0), Size::new(318.0, 40.0));
    let mut frames = 0;
    while state.moving() && frames < 120 {
        frames += 1;
        state.tick(start + Duration::from_secs_f32(frames as f32 / 60.0));
        let next_above = state.y.value > state.y.target;
        if next_above && !above {
            peaks += 1;
        }
        above = next_above;
        let glass = state.glass_bounds(bounds);
        max_height = max_height.max(glass.height);
        assert!((glass.center() - bounds.center()).x.abs() < 0.001);
        assert!(glass.y >= 0.0 && glass.y + glass.height <= 54.0);
    }
    assert!(peaks >= 2, "expected two visible rebounds, got {peaks}");
    assert!((36..=48).contains(&frames), "settled after {frames} frames");
    assert!(max_height > 46.0 && max_height < 48.0);
    assert_eq!(state.y.value, 1.130);
    assert!(state.last_tick.is_none());
}

#[test]
fn interrupted_motion_keeps_position_and_velocity_and_returns_to_rest() {
    let mut state = JellyState::default();
    state.retarget(true, false);
    state.x.tick(0.05);
    state.y.tick(0.05);
    let before = (
        state.x.value,
        state.x.velocity,
        state.y.value,
        state.y.velocity,
    );
    state.retarget(true, true);
    assert_eq!(
        before,
        (
            state.x.value,
            state.x.velocity,
            state.y.value,
            state.y.velocity
        )
    );
    assert!(state.x.target > 1.020 && state.y.target > 1.065);
    state.retarget(false, false);
    for _ in 0..120 {
        state.x.tick(1.0 / 60.0);
        state.y.tick(1.0 / 60.0);
    }
    assert!(!state.moving());
    assert_eq!((state.x.value, state.y.value), (1.0, 1.0));
}

struct ClipboardStub;
impl Clipboard for ClipboardStub {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
}

fn search(open: bool) -> JellySearch<'static> {
    let content: Element<'static, Message> = if open {
        text_input("Search", "")
            .id("jelly-search-test")
            .on_input(Message::SearchInputChanged)
            .into()
    } else {
        button(text("Search"))
            .on_press(Message::ToggleSearchDropdown)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };
    JellySearch::new(content, 318.0, PeekPalette::cinema(), 1.0)
}

#[test]
fn button_to_input_preserves_motion_layout_events_and_keyboard_focus() {
    let renderer = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(iced::Renderer::new(
            iced::Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ))
        .expect("tiny-skia renderer");
    let mut search = search(false);
    let mut tree = Tree::new(&search as &dyn Widget<Message, iced::Theme, iced::Renderer>);
    let node = search.layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(600.0, 80.0)),
    );
    let viewport = Rectangle::with_size(Size::new(600.0, 80.0));
    let cursor = mouse::Cursor::Available(Point::new(50.0, 20.0));
    let mut messages = Vec::new();
    let mut dispatch = |search: &mut JellySearch<'_>,
                        tree: &mut Tree,
                        node: &layout::Node,
                        event: Event,
                        cursor| {
        let mut shell = Shell::new(&mut messages);
        search.update(
            tree,
            &event,
            Layout::new(node),
            cursor,
            &renderer,
            &mut ClipboardStub,
            &mut shell,
            &viewport,
        );
        shell.redraw_request()
    };
    dispatch(
        &mut search,
        &mut tree,
        &node,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        cursor,
    );
    let now = Instant::now() + Duration::from_millis(40);
    dispatch(
        &mut search,
        &mut tree,
        &node,
        Event::Window(window::Event::RedrawRequested(now)),
        cursor,
    );
    let before = {
        let state = tree.state.downcast_ref::<JellyState>();
        (state.y.value, state.y.velocity)
    };
    dispatch(
        &mut search,
        &mut tree,
        &node,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        cursor,
    );
    let mut input = super::tests::search(true);
    tree.diff(&input as &dyn Widget<Message, iced::Theme, iced::Renderer>);
    let input_node = input.layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(600.0, 80.0)),
    );
    assert_eq!(node.bounds(), input_node.bounds());
    let state = tree.state.downcast_ref::<JellyState>();
    assert_eq!(before, (state.y.value, state.y.velocity));
    // This is the same operation used by Ctrl+F, with no pointer over the capsule.
    input.operate(
        &mut tree,
        Layout::new(&input_node),
        &renderer,
        &mut widget::operation::focusable::focus("jelly-search-test".into()),
    );
    dispatch(
        &mut input,
        &mut tree,
        &input_node,
        Event::Window(window::Event::RedrawRequested(
            now + Duration::from_millis(16),
        )),
        mouse::Cursor::Unavailable,
    );
    assert_eq!(tree.state.downcast_ref::<JellyState>().y.target, 1.130);
    dispatch(
        &mut input,
        &mut tree,
        &input_node,
        Event::Window(window::Event::Unfocused),
        cursor,
    );
    assert_eq!(tree.state.downcast_ref::<JellyState>().y.target, 1.0);
    drop(dispatch);
    assert!(
        matches!(messages.as_slice(), [Message::ToggleSearchDropdown]),
        "{messages:?}"
    );
}

#[test]
fn idle_closed_search_does_not_schedule_animation() {
    let mut state = JellyState::default();
    assert!(!state.retarget(false, false));
    assert!(!state.moving());
    assert!(state.last_tick.is_none());
}
