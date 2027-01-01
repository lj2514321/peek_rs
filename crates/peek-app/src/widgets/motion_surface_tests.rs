use super::*;
use iced::advanced::renderer::Headless;
use iced::event::Status;
use iced::keyboard::{self, Key, Location, Modifiers, key};
use iced::widget::{Space, button, container};
use iced::{Padding, Point};

struct DummyClipboard;

impl Clipboard for DummyClipboard {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
}

fn renderer() -> iced::Renderer {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(iced::Renderer::new(
            iced::Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ))
        .expect("tiny-skia renderer")
}

/// A predictable control using both cursor-based mouse and position-based touch input.
/// Its keyboard path lets tests prove that an exiting surface does not dispatch actions.
struct Probe;

impl Widget<Message, iced::Theme, iced::Renderer> for Probe {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(80.0), Length::Fixed(40.0))
    }

    fn layout(&mut self, _: &mut Tree, _: &iced::Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(80.0, 40.0))
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(layout.bounds()) =>
            {
                shell.publish(Message::ToggleCompactDock);
            }
            Event::Mouse(mouse::Event::CursorMoved { position })
                if cursor.is_over(layout.bounds()) =>
            {
                shell.publish(Message::SetCardWidth(position.x));
            }
            Event::Touch(iced::touch::Event::FingerPressed { position, .. })
                if layout.bounds().contains(*position) =>
            {
                shell.publish(Message::ToggleCompactDock);
            }
            Event::Keyboard(_) | Event::InputMethod(_) => shell.publish(Message::ClearToast),
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

fn probe() -> Element<'static, Message> {
    Element::new(Probe)
}

fn key_press(named: key::Named) -> Event {
    let key = Key::Named(named);
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: key::Physical::Code(key::Code::Space),
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        text: None,
        repeat: false,
    })
}

fn pump(
    surface: MotionSurface<'_>,
    origin: Point,
    events: &[(Event, mouse::Cursor)],
) -> (Vec<Message>, Vec<Status>) {
    let renderer = renderer();
    let mut element: Element<'_, Message> = surface.into();
    let mut tree = Tree::new(element.as_widget());
    let node = element
        .as_widget_mut()
        .layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(600.0, 400.0)),
        )
        .move_to(origin);
    let viewport = Rectangle::new(Point::ORIGIN, Size::new(600.0, 400.0));
    let mut messages = Vec::new();
    let mut statuses = Vec::new();
    let mut clipboard = DummyClipboard;
    for (event, cursor) in events {
        // A captured event must never carry over to the following synthetic input.
        let mut shell = Shell::new(&mut messages);
        element.as_widget_mut().update(
            &mut tree,
            event,
            Layout::new(&node),
            *cursor,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        statuses.push(shell.event_status());
    }
    (messages, statuses)
}

fn press() -> Event {
    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
}
fn at(x: f32, y: f32) -> mouse::Cursor {
    mouse::Cursor::Available(Point::new(x, y))
}

#[test]
fn translated_and_scaled_surface_hits_visual_position_and_maps_cursor_event() {
    let surface = MotionSurface::new(probe()).translate(75.0, 20.0).scale(0.8);
    let visual = Point::new(190.0, 110.0);
    let (messages, _) = pump(
        surface,
        Point::new(100.0, 80.0),
        &[
            (press(), mouse::Cursor::Available(visual)),
            (
                Event::Mouse(mouse::Event::CursorMoved { position: visual }),
                mouse::Cursor::Available(visual),
            ),
            (press(), at(140.0, 100.0)),
        ],
    );
    assert!(
        matches!(messages.as_slice(), [Message::ToggleCompactDock, Message::SetCardWidth(x)] if (*x - 108.75).abs() < 0.01),
        "{messages:?}"
    );
}

#[test]
fn scaled_surface_transforms_touch_position_using_the_same_inverse() {
    let surface = MotionSurface::new(probe()).translate(75.0, 20.0).scale(0.8);
    let (messages, _) = pump(
        surface,
        Point::new(100.0, 80.0),
        &[
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(1),
                    position: Point::new(190.0, 110.0),
                }),
                mouse::Cursor::Unavailable,
            ),
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(2),
                    position: Point::new(140.0, 100.0),
                }),
                mouse::Cursor::Unavailable,
            ),
        ],
    );
    assert!(
        matches!(messages.as_slice(), [Message::ToggleCompactDock]),
        "{messages:?}"
    );
}

#[test]
fn exiting_surface_blocks_mouse_and_keyboard_actions_and_keeps_escape_local() {
    let (messages, statuses) = pump(
        MotionSurface::new(probe()).interactive(false).barrier(),
        Point::ORIGIN,
        &[
            (press(), at(30.0, 20.0)),
            (key_press(key::Named::Space), at(30.0, 20.0)),
            (key_press(key::Named::Escape), at(30.0, 20.0)),
        ],
    );
    assert!(
        matches!(messages.as_slice(), [Message::CloseOverlays]),
        "{messages:?}"
    );
    assert!(
        statuses.iter().all(|s| *s == Status::Captured),
        "{statuses:?}"
    );
}

#[test]
fn partial_disclosure_does_not_activate_mouse_or_touch_in_clipped_region() {
    let (messages, _) = pump(
        MotionSurface::new(probe()).reveal(0.5),
        Point::ORIGIN,
        &[
            (press(), at(20.0, 30.0)),
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(1),
                    position: Point::new(20.0, 30.0),
                }),
                mouse::Cursor::Unavailable,
            ),
        ],
    );
    assert!(
        messages.is_empty(),
        "clipped content received an activation {messages:?}"
    );
}

#[test]
fn zero_height_disclosure_has_no_pointer_activation() {
    let (messages, _) = pump(
        MotionSurface::new(probe()).reveal(0.0).interactive(false),
        Point::ORIGIN,
        &[
            (press(), at(20.0, 10.0)),
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(1),
                    position: Point::new(20.0, 10.0),
                }),
                mouse::Cursor::Unavailable,
            ),
        ],
    );
    assert!(messages.is_empty(), "{messages:?}");
}

#[test]
fn search_barrier_keeps_top_input_keyboard_and_pointer_path_open() {
    let content = container(Space::new().width(400).height(240)).padding(Padding {
        top: 54.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });
    let (messages, statuses) = pump(
        MotionSurface::new(content).barrier_below(54.0),
        Point::ORIGIN,
        &[
            (press(), at(30.0, 20.0)),
            (press(), at(30.0, 80.0)),
            (key_press(key::Named::Space), at(30.0, 80.0)),
            (
                Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::CTRL)),
                at(30.0, 80.0),
            ),
            (
                Event::InputMethod(iced::advanced::input_method::Event::Commit("检索".into())),
                at(30.0, 80.0),
            ),
            (key_press(key::Named::Escape), at(30.0, 80.0)),
        ],
    );
    assert!(
        matches!(messages.as_slice(), [Message::CloseOverlays]),
        "{messages:?}"
    );
    assert_eq!(
        statuses,
        vec![
            Status::Ignored,
            Status::Captured,
            Status::Ignored,
            Status::Ignored,
            Status::Ignored,
            Status::Captured
        ]
    );
}

#[test]
fn menu_keys_emit_navigation_and_confirmation_while_open() {
    let (messages, statuses) = pump(
        MotionSurface::new(Space::new().width(80).height(40))
            .barrier()
            .menu_keys(),
        Point::ORIGIN,
        &[
            (key_press(key::Named::ArrowDown), at(20.0, 20.0)),
            (key_press(key::Named::ArrowUp), at(20.0, 20.0)),
            (key_press(key::Named::Enter), at(20.0, 20.0)),
        ],
    );
    assert!(
        matches!(
            messages.as_slice(),
            [
                Message::SettingsMenuStep(1),
                Message::SettingsMenuStep(-1),
                Message::SettingsMenuConfirm
            ]
        ),
        "{messages:?}"
    );
    assert!(statuses.iter().all(|s| *s == Status::Captured));
}

#[test]
fn exiting_menu_ignores_selection_keys() {
    let (messages, statuses) = pump(
        MotionSurface::new(probe())
            .interactive(false)
            .barrier()
            .menu_keys(),
        Point::ORIGIN,
        &[
            (key_press(key::Named::ArrowDown), at(20.0, 20.0)),
            (key_press(key::Named::Enter), at(20.0, 20.0)),
        ],
    );
    assert!(messages.is_empty(), "{messages:?}");
    assert!(statuses.iter().all(|s| *s == Status::Captured));
}

#[test]
fn menu_anchor_records_visual_bounds_after_transform() {
    let field = button(Space::new().width(80).height(40))
        .padding(0)
        .on_press(Message::SettingsOpenMenu(
            crate::messages::SettingsMenu::Bitrate,
            Rectangle::default(),
        ));
    let (messages, _) = pump(
        MotionSurface::new(field)
            .translate(50.0, 20.0)
            .scale(0.8)
            .menu_anchor(),
        Point::ORIGIN,
        &[
            (press(), at(90.0, 40.0)),
            (
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                at(90.0, 40.0),
            ),
        ],
    );
    let [Message::SettingsOpenMenu(crate::messages::SettingsMenu::Bitrate, bounds)] =
        messages.as_slice()
    else {
        panic!("missing transformed menu anchor {messages:?}");
    };
    assert!(
        (bounds.x - 58.0).abs() < 0.01 && (bounds.y - 24.0).abs() < 0.01,
        "{bounds:?}"
    );
    assert!(
        (bounds.width - 64.0).abs() < 0.01 && (bounds.height - 32.0).abs() < 0.01,
        "{bounds:?}"
    );
}

#[test]
fn menu_anchor_inherits_ancestor_presentation_transform() {
    let field = button(Space::new().width(80).height(40))
        .padding(0)
        .on_press(Message::SettingsOpenMenu(
            crate::messages::SettingsMenu::Bitrate,
            Rectangle::default(),
        ));
    let (messages, _) = pump(
        MotionSurface::new(MotionSurface::new(field).menu_anchor())
            .translate(50.0, 20.0)
            .scale(0.8),
        Point::new(100.0, 80.0),
        &[
            (press(), at(190.0, 120.0)),
            (
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                at(190.0, 120.0),
            ),
        ],
    );
    let [Message::SettingsOpenMenu(crate::messages::SettingsMenu::Bitrate, bounds)] =
        messages.as_slice()
    else {
        panic!("missing ancestor-transformed anchor {messages:?}");
    };
    assert!(
        (bounds.x - 158.0).abs() < 0.01 && (bounds.y - 104.0).abs() < 0.01,
        "{bounds:?}"
    );
    assert!(
        (bounds.width - 64.0).abs() < 0.01 && (bounds.height - 32.0).abs() < 0.01,
        "{bounds:?}"
    );
}

#[test]
fn search_barrier_uses_touch_position_when_mouse_cursor_is_unavailable() {
    let content = container(Space::new().width(400).height(240)).padding(Padding {
        top: 54.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });
    let (messages, statuses) = pump(
        MotionSurface::new(content).barrier_below(54.0),
        Point::ORIGIN,
        &[
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(1),
                    position: Point::new(30.0, 20.0),
                }),
                mouse::Cursor::Unavailable,
            ),
            (
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: iced::touch::Finger(2),
                    position: Point::new(30.0, 80.0),
                }),
                mouse::Cursor::Unavailable,
            ),
        ],
    );
    assert!(messages.is_empty(), "{messages:?}");
    assert_eq!(statuses, vec![Status::Ignored, Status::Captured]);
}

#[test]
fn closing_then_reopening_clears_child_press_before_release() {
    let renderer = renderer();
    let field = || {
        button(Space::new().width(80).height(40))
            .padding(0)
            .on_press(Message::ClearToast)
    };
    let mut element: Element<'_, Message> = MotionSurface::new(field()).into();
    let mut tree = Tree::new(element.as_widget());
    let limits = layout::Limits::new(Size::ZERO, Size::new(600.0, 400.0));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let viewport = Rectangle::new(Point::ORIGIN, Size::new(600.0, 400.0));
    let mut clipboard = DummyClipboard;
    let mut messages = Vec::new();
    {
        let mut shell = Shell::new(&mut messages);
        element.as_widget_mut().update(
            &mut tree,
            &press(),
            Layout::new(&node),
            at(20.0, 20.0),
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
    }
    let closed: Element<'_, Message> = MotionSurface::new(field()).interactive(false).into();
    tree.diff(closed.as_widget());
    let mut reopened: Element<'_, Message> = MotionSurface::new(field()).into();
    tree.diff(reopened.as_widget());
    let node = reopened
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    {
        let mut shell = Shell::new(&mut messages);
        reopened.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            Layout::new(&node),
            at(20.0, 20.0),
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
    }
    assert!(
        messages.is_empty(),
        "a press from before closing survived into the reopened surface {messages:?}"
    );
}
