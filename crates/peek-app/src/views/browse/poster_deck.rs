//! The slanted artwork and its pointer targets share the same local coordinates.
use super::{HeroStage, POSTER_H, POSTER_W, STAGE_H};
use crate::image_cache::cache_key_for_url;
use crate::messages::Message;
use crate::motion::{HeroTurn, PosterSource};
use crate::theme::{PeekPalette, RADIUS_CARD};
use crate::views::cards::placeholder_box;
use iced::widget::{Shader, container, image::Handle, shader, stack};
use iced::{Element, Event, Padding, Point, Rectangle, mouse};
use peek_domain::MediaItem;
use peek_gpu::posters::{PosterStack, Print};

const RIGHT: f32 = 32.0;

pub(super) fn front_rect(deck: Rectangle) -> Rectangle {
    Rectangle {
        x: deck.x + deck.width - RIGHT - POSTER_W,
        y: deck.center_y() - POSTER_H * 0.5,
        width: POSTER_W,
        height: POSTER_H,
    }
}

#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    y: f32,
    degrees: f32,
}

const FRONT: Pose = Pose {
    x: 0.,
    y: 0.,
    degrees: 0.,
};
const PREV: Pose = Pose {
    x: -15.,
    y: 5.,
    degrees: -11.,
};
const NEXT: Pose = Pose {
    x: 8.,
    y: -5.,
    degrees: 8.,
};

impl Pose {
    fn toward(self, end: Self, t: f32) -> Self {
        Self {
            x: self.x + (end.x - self.x) * t,
            y: self.y + (end.y - self.y) * t,
            degrees: self.degrees + (end.degrees - self.degrees) * t,
        }
    }

    fn center(self, width: f32) -> [f32; 2] {
        [
            width - RIGHT - POSTER_W * 0.5 + self.x,
            STAGE_H * 0.5 + self.y,
        ]
    }

    fn contains(self, point: Point, width: f32) -> bool {
        let [cx, cy] = self.center(width);
        let (x, y) = (point.x - cx, point.y - cy);
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let dx = ((x * cos + y * sin).abs() - POSTER_W * 0.5 + RADIUS_CARD).max(0.);
        let dy = ((y * cos - x * sin).abs() - POSTER_H * 0.5 + RADIUS_CARD).max(0.);
        dx * dx + dy * dy <= RADIUS_CARD * RADIUS_CARD
    }
}

fn ease(start: f32, end: f32, t: f32) -> f32 {
    let x = ((t - start) / (end - start)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}

struct Deck<'a> {
    item: &'a MediaItem,
    count: usize,
    art: [Option<Handle>; 3],
    turn: Option<&'a HeroTurn>,
    hidden: bool,
    palette: PeekPalette,
}

impl Deck<'_> {
    fn hit(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<i8> {
        let pt = cursor.position_in(bounds)?;
        if self.hidden || self.turn.is_some() {
            None
        } else if FRONT.contains(pt, bounds.width) {
            Some(0)
        } else if self.count > 1 && NEXT.contains(pt, bounds.width) {
            Some(1)
        } else if self.count > 2 && PREV.contains(pt, bounds.width) {
            Some(-1)
        } else {
            None
        }
    }

    fn layers(&self, hovered: Option<i8>, width: f32) -> Vec<Print> {
        let mut cards = Vec::with_capacity(3);
        let shadow = if self.palette.is_light { 0.24 } else { 0.44 };
        let mut push = |image: &Option<Handle>, pose: Pose, projection: f32, hot: bool| {
            cards.push(Print {
                image: image.clone(),
                center: pose.center(width),
                angle: pose.degrees.to_radians(),
                projection,
                shadow,
                highlighted: hot,
            });
        };
        let [front, prev, next] = &self.art;
        if let Some(turn) = self.turn {
            let t = turn.progress;
            let forward = turn.direction > 0 || self.count == 2;
            let (source, target, following, retiring) = if forward {
                (NEXT, PREV, next, prev)
            } else {
                (PREV, NEXT, prev, next)
            };
            // Exchange draw order only when the two inside edges are separated.
            let travel = ease(0.0, 1.0, t);
            let spread = if t <= 0.0 || t >= 1.0 {
                0.0
            } else {
                (std::f32::consts::PI * t).sin().powi(2)
            };
            let span = ((width - 68.0) * 0.5).min(POSTER_W);
            let projection = 1.0 - spread * (1.0 - span / POSTER_W);
            let right_x = RIGHT - 26.0 + (POSTER_W - span) * 0.5;
            let left = Pose {
                x: right_x - span - 16.,
                y: if forward { 5. } else { -7. },
                degrees: -2.5,
            };
            let right = Pose {
                x: right_x,
                y: if forward { -7. } else { 5. },
                degrees: 2.0,
            };
            let (lift, retreat, tilt) = if forward {
                (right, left, -projection)
            } else {
                (left, right, projection)
            };
            let from = if turn.replacement { FRONT } else { source };
            let to = if self.count <= 2 { NEXT } else { target };
            let incoming = from.toward(FRONT, travel).toward(lift, spread);
            let outgoing = FRONT.toward(to, travel).toward(retreat, spread);
            // The third print tucks behind the right-hand print before it changes.
            if self.count > 2 {
                let cover = if forward { incoming } else { outgoing };
                if t < 0.5 {
                    push(
                        &turn.trailing,
                        target.toward(cover, ease(0., 0.42, t)),
                        -projection,
                        false,
                    );
                } else {
                    push(
                        following,
                        cover.toward(source, ease(0.58, 1., t)),
                        -projection,
                        false,
                    );
                }
            }
            if t < 0.5 {
                push(front, incoming, tilt, false);
                push(&turn.outgoing, outgoing, -tilt, false);
            } else {
                if turn.replacement && t < 0.83 {
                    // When shuffling, the outgoing cover belongs to the old batch.
                    // Hide it under the new front before revealing its replacement.
                    let tuck = ease(0.5, 0.83, t);
                    push(&turn.outgoing, outgoing.toward(incoming, tuck), -tilt, false);
                } else if self.count > 1 {
                    let back = if self.count == 2 { next } else { retiring };
                    let reveal = if turn.replacement { ease(0.83, 1.0, t) } else { 1.0 };
                    push(back, incoming.toward(outgoing, reveal), -tilt, false);
                }
                push(front, incoming, tilt, false);
            }
        } else {
            if self.count > 2 {
                push(prev, PREV, 1., hovered == Some(-1));
            }
            if self.count > 1 {
                push(next, NEXT, 1., hovered == Some(1));
            }
            if !self.hidden && front.is_some() {
                push(front, FRONT, 1., hovered == Some(0));
            }
        }
        cards
    }
}

impl shader::Program<Message> for Deck<'_> {
    type State = Option<i8>;
    type Primitive = PosterStack;

    fn update(
        &self,
        pressed: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *pressed = self.hit(bounds, cursor);
                pressed.map(|_| shader::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let side = pressed.take()?;
                if self.hit(bounds, cursor) != Some(side) {
                    return Some(shader::Action::capture());
                }
                let message = if side == 0 {
                    Message::OpenDetail(self.item.clone(), None)
                } else {
                    Message::HeroStep(side)
                };
                Some(shader::Action::publish(message).and_capture())
            }
            Event::Mouse(mouse::Event::CursorLeft)
            | Event::Window(iced::window::Event::Unfocused) => {
                *pressed = None;
                None
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        _: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.hit(bounds, cursor).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(&self, _: &Self::State, cursor: mouse::Cursor, bounds: Rectangle) -> PosterStack {
        let base = self.palette.tonal_surface;
        let accent = self.palette.accent_light;
        PosterStack {
            layers: self.layers(self.hit(bounds, cursor), bounds.width),
            size: [POSTER_W, POSTER_H],
            radius: RADIUS_CARD,
            base: [base.r, base.g, base.b],
            accent: [accent.r, accent.g, accent.b],
        }
    }
}

pub(super) fn build<'a>(s: &HeroStage<'a>, active: usize, width: f32) -> Element<'a, Message> {
    let items = &s.daily.items;
    let count = items.len();
    let item = &items[active];
    let art = [active, (active + count - 1) % count, (active + 1) % count].map(|idx| {
        items[idx]
            .image_uri
            .as_ref()
            .and_then(|url| s.images.get(&cache_key_for_url(url)))
            .cloned()
    });
    let hidden = s.motion.hidden_card(PosterSource::Hero) == Some(item.id.as_str());
    let turn = s.motion.hero_turn.as_ref();
    let placeholder = !hidden && art[0].is_none() && turn.is_none();
    let deck = Shader::new(Deck {
        item,
        count,
        art,
        turn,
        hidden,
        palette: s.palette,
    })
    .width(width)
    .height(STAGE_H);
    if placeholder {
        let fallback = placeholder_box(POSTER_W, POSTER_H, &item.name, s.palette);
        stack![
            deck,
            container(fallback).padding(Padding {
                left: width - RIGHT - POSTER_W,
                top: 28.,
                ..Padding::ZERO
            })
        ]
        .into()
    } else {
        deck.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peek_domain::AppThemePreset;

    #[test]
    fn handoff_keeps_both_covers_separate_and_lands_upright() {
        let item = MediaItem::default();
        let image = |n| Some(Handle::from_rgba(1, 1, vec![n, 0, 0, 255]));
        for direction in [-1, 1] {
            let mut turn = HeroTurn {
                progress: 0.0, direction, outgoing: image(1), trailing: image(3), replacement: false,
            };
            let current = image(2);
            let mut deck = Deck {
                item: &item, count: 5, hidden: false, turn: None,
                palette: PeekPalette::for_preset(AppThemePreset::MorandiLightSage),
                art: [current.clone(), image(4), image(5)],
            };
            deck.art[if direction > 0 { 1 } else { 2 }] = turn.outgoing.clone();
            for width in [294., 314., 416., 448.] {
                for t in [0.49, 0.51, 1.0] {
                    turn.progress = t;
                    let cards = Deck { art: deck.art.clone(), turn: Some(&turn), ..deck }.layers(None, width);
                    let top = &cards[2];
                    let expected = if t < 0.5 { &turn.outgoing } else { &current };
                    assert_eq!(top.image.as_ref().map(Handle::id), expected.as_ref().map(Handle::id));
                    if t == 1.0 {
                        assert_eq!(top.center, FRONT.center(width));
                        assert_eq!(top.angle, 0.);
                        assert_eq!(top.projection.abs(), 1.);
                    } else {
                        let half_width = |p: &Print| {
                            let (s, c) = p.angle.sin_cos();
                            (POSTER_W * p.projection.abs() * c + POSTER_H * s.abs()) * 0.5
                        };
                        let gap = (top.center[0] - cards[1].center[0]).abs()
                            - half_width(top) - half_width(&cards[1]);
                        assert!(gap > 0., "layer change while overlapping by {} px", -gap);
                    }
                }
            }
        }
    }
}
