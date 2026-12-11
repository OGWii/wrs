//! Drawing commands for the shared HOME controller screens.
//!
//! The application owns its font, coordinate transform, and presentation.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Color {
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 255,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Valid drawing inputs have finite coordinates and positive finite size.
    pub fn is_valid(self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Return the visible intersection. Empty or non-finite rectangles vanish.
    pub fn intersect(self, other: Self) -> Option<Self> {
        if !self.is_valid() || !other.is_valid() {
            return None;
        }
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then_some(Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

/// Canvas for the Controllers screens. Use a 640×480 or 852×480 logical
/// viewport and transform to the app's physical framebuffer in the backend.
pub trait MenuCanvas {
    fn logical_width(&self) -> u16;
    fn fill(&mut self, bounds: Rect, color: Color);
    fn draw_text(&mut self, x: f32, y: f32, text: &str, scale: f32, color: Color, centered: bool);
}

pub(crate) const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

pub fn draw_home_focus_glow(frame: &mut impl MenuCanvas, bounds: Rect) {
    const SIZE: i32 = 8;
    let height = bounds.height as i32;
    let radius = 6.min(height / 2);
    let color_at = |dx: i32, dy: i32| {
        let distance = libm::sqrtf((dx * dx + dy * dy) as f32) - radius as f32;
        let t = 1.0 - distance / SIZE as f32;
        (distance > 0.0 && t > 0.0).then(|| Color {
            alpha: (130.0 * t * t * (3.0 - 2.0 * t)) as u8,
            ..Color::rgb(79, 184, 255)
        })
    };
    let r = radius as f32;
    let middle = height - 2 * radius;
    if middle > 0 {
        for dx in radius + 1..radius + SIZE {
            if let Some(color) = color_at(dx, 0) {
                let x = r - dx as f32;
                frame.fill(rect(bounds.x + x, bounds.y + r, 1.0, middle as f32), color);
                frame.fill(
                    rect(
                        bounds.x + bounds.width - x - 1.0,
                        bounds.y + r,
                        1.0,
                        middle as f32,
                    ),
                    color,
                );
            }
        }
    }
    for row in (-SIZE..radius).chain(height - radius..height + SIZE) {
        let dy = (radius - row).max(row - (height - 1 - radius)).max(0);
        let y = bounds.y + row as f32;
        if let Some(color) = color_at(0, dy) {
            frame.fill(rect(bounds.x + r, y, bounds.width - 2.0 * r, 1.0), color);
        }
        for dx in 1..radius + SIZE {
            if let Some(color) = color_at(dx, dy) {
                let x = r - dx as f32;
                frame.fill(rect(bounds.x + x, y, 1.0, 1.0), color);
                frame.fill(rect(bounds.x + bounds.width - x - 1.0, y, 1.0, 1.0), color);
            }
        }
    }
}

pub fn draw_home_gradient(frame: &mut impl MenuCanvas, bounds: Rect, stops: [Color; 4]) {
    let height = bounds.height as usize;
    let radius = 6usize.min(height / 2);
    let mut row = 0;
    while row < height {
        let edge = row.min(height - 1 - row);
        let (inset, rows) = if edge < radius {
            let dy = (radius - edge) as f32 - 0.5;
            let r = radius as f32;
            (r - libm::sqrtf(r * r - dy * dy), 1)
        } else {
            (0.0, 4.min(height - radius - row))
        };
        frame.fill(
            rect(
                bounds.x + inset,
                bounds.y + row as f32,
                bounds.width - inset * 2.0,
                rows as f32,
            ),
            gradient_color(stops, (row as f32 + rows as f32 / 2.0) / bounds.height),
        );
        row += rows;
    }
}

pub fn gradient_color(stops: [Color; 4], position: f32) -> Color {
    // Convert the bounded position to 8-bit fixed point. Avoid float floor and
    // round, which are unavailable in the Wii no_std target.
    let scaled = (position.clamp(0.0, 1.0) * 768.0) as u16;
    let index = ((scaled / 256) as usize).min(2);
    let amount = scaled - index as u16 * 256;
    let a = stops[index];
    let b = stops[index + 1];
    let mix = |left: u8, right: u8| {
        let left = u16::from(left);
        let right = u16::from(right);
        ((left * (256 - amount) + right * amount + 128) / 256) as u8
    };
    Color {
        red: mix(a.red, b.red),
        green: mix(a.green, b.green),
        blue: mix(a.blue, b.blue),
        alpha: mix(a.alpha, b.alpha),
    }
}
