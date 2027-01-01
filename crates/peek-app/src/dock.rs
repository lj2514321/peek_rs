//! Centered Magic UI `<Dock direction="middle">` geometry in logical pixels.
//! Keeps a constant outer `stage_height` so magnified icons bloom symmetrically
//! above and below the refractive glass bar without shifting overlays above.
use iced::{Point, Rectangle, Size};

use crate::icons::Icon;
use crate::messages::Tab;

pub const ITEMS: [(Tab, Icon, &str); 6] = [
    (Tab::Home, Icon::Home, "首页"),
    (Tab::Library, Icon::Library, "媒体库"),
    (Tab::Favorites, Icon::Heart, "收藏"),
    (Tab::Actors, Icon::People, "演员"),
    (Tab::Local, Icon::Folder, "本地"),
    (Tab::Settings, Icon::Settings, "设置"),
];
pub const COUNT: usize = ITEMS.len();
pub const DIVIDER_BEFORE: usize = 4;
pub const DIVIDER_WIDTH: f32 = 10.0;
pub const GAP: f32 = 6.0;
pub const BOTTOM: f32 = 16.0;
const INSET: f32 = 10.0;

pub fn tab_index(tab: Tab) -> usize {
    ITEMS
        .iter()
        .position(|item| item.0 == tab)
        .expect("every tab has a dock icon")
}

#[derive(Debug, Clone, Copy)]
pub struct DockLayout {
    /// Exact outer widget bounds (`width × stage_height`).
    pub bounds: Rectangle,
    /// Height of the refractive glass capsule (`58.0` normal / `50.0` compact).
    pub bar_height: f32,
    /// Outer layout height (`68.0` normal / `58.0` compact) leaving room for middle breakout.
    pub stage_height: f32,
    /// Unclamped circular diameter for each slot.
    pub widths: [f32; COUNT],
    /// Slot centers in dock-local X (`0..bounds.width`).
    pub centers: [f32; COUNT],
    /// Resting circle diameter (`42.0` normal / `36.0` compact).
    pub base: f32,
    /// Peak magnified circle diameter (`64.0` normal / `54.0` compact).
    pub peak: f32,
    /// Horizontal proximity falloff radius (`140.0` normal / `116.0` compact).
    pub distance: f32,
}

impl DockLayout {
    pub fn new(window: Size, compact: bool, zoom: [f32; COUNT], retract: f32) -> Self {
        let compact = compact || window.width < 920.0;
        let (base, peak, bar_height, stage_height, distance) = if compact {
            (36.0, 54.0, 50.0, 58.0, 116.0)
        } else {
            (42.0, 64.0, 58.0, 68.0, 140.0)
        };
        let widths = zoom.map(|z| base + (peak - base) * z.clamp(0.0, 1.06));
        let mut x = INSET;
        let centers = std::array::from_fn(|i| {
            if i == DIVIDER_BEFORE {
                x += DIVIDER_WIDTH + GAP;
            }
            let center = x + widths[i] * 0.5;
            x += widths[i] + GAP;
            center
        });
        let width = x - GAP + INSET;
        let stage_pad = (stage_height - bar_height) * 0.5;
        let bounds = Rectangle {
            x: (window.width - width) * 0.5,
            y: window.height - BOTTOM - bar_height - stage_pad + retract.clamp(0.0, 1.0) * 88.0,
            width,
            height: stage_height,
        };
        Self {
            bounds,
            bar_height,
            stage_height,
            widths,
            centers,
            base,
            peak,
            distance,
        }
    }

    /// Bottom padding for the outer `stage_height` container so the glass bar
    /// rests at exact `BOTTOM` logical pixels above the window edge.
    pub fn stage_bottom(&self) -> f32 {
        BOTTOM - (self.stage_height - self.bar_height) * 0.5
    }

    pub fn contains(&self, [x, y]: [f32; 2]) -> bool {
        self.bounds.contains(Point::new(x, y))
    }

    /// Smooth cosine bell falloff over `self.distance` around the pointer X.
    /// Keeps horizontal magnification active while drag-scrubbing even if Y drifts.
    pub fn magnification(&self, pointer: [f32; 2], scrubbing: bool) -> [f32; COUNT] {
        if !scrubbing && !self.contains(pointer) {
            return [0.0; COUNT];
        }
        let x = pointer[0] - self.bounds.x;
        self.centers.map(|center| {
            let u = ((x - center).abs() / self.distance).clamp(0.0, 1.0);
            0.5 * (1.0 + (u * std::f32::consts::PI).cos())
        })
    }

    /// Use fractional slot indices for the spring so zooming never detaches
    /// the selected lens from its icon, including across the separator.
    pub fn slot_at(&self, window_x: f32) -> f32 {
        let x = window_x - self.bounds.x;
        for (i, pair) in self.centers.windows(2).enumerate() {
            if x <= pair[1] {
                return i as f32 + ((x - pair[0]) / (pair[1] - pair[0])).max(0.0);
            }
        }
        (COUNT - 1) as f32
    }

    /// Split gaps between button edges. The midpoint between centers can be
    /// inside the wider button while its neighbor is still expanding.
    pub fn scrub_index(&self, window_x: f32) -> usize {
        let x = window_x - self.bounds.x;
        for i in 0..COUNT - 1 {
            let right = self.centers[i] + self.widths[i] * 0.5;
            let next_left = self.centers[i + 1] - self.widths[i + 1] * 0.5;
            if x < (right + next_left) * 0.5 {
                return i;
            }
        }
        COUNT - 1
    }

    pub fn sample(&self, values: &[f32; COUNT], slot: f32) -> f32 {
        let slot = slot.clamp(0.0, (COUNT - 1) as f32);
        let i = (slot as usize).min(COUNT - 2);
        values[i] + (values[i + 1] - values[i]) * (slot - i as f32)
    }
}
