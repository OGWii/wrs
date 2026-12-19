//! Draw the shared controller menu into an application-owned Y0 Cb Y1 Cr XFB.
use crate::menu_canvas::{Color, MenuCanvas, Rect, rect};

// The full video driver requires PowerPC. Share just its portable conversion.
#[path = "../../../hardware/ogc-video/src/xfb_rgb.rs"]
mod xfb_rgb;

pub struct XfbMenuCanvas<'a> {
    words: &'a mut [u32],
    width: usize,
    height: usize,
    stride: usize,
}

impl<'a> XfbMenuCanvas<'a> {
    /// Borrow a writable back buffer, not a displayed or GX-owned framebuffer.
    /// Width and height are physical pixels; stride is in packed u32 pairs.
    pub fn new(
        words: &'a mut [u32],
        width: usize,
        height: usize,
        stride_words: usize,
    ) -> Option<Self> {
        if width == 0
            || height == 0
            || !width.is_multiple_of(2)
            || width > u16::MAX as usize
            || height > u16::MAX as usize
            || stride_words < width / 2
            || stride_words.checked_mul(height)? > words.len()
        {
            return None;
        }
        Some(Self {
            words,
            width,
            height,
            stride: stride_words,
        })
    }
}

impl MenuCanvas for XfbMenuCanvas<'_> {
    fn logical_width(&self) -> u16 {
        640
    }

    fn fill(&mut self, bounds: Rect, color: Color) {
        let Some(r) = bounds.intersect(rect(0.0, 0.0, 640.0, 480.0)) else {
            return;
        };
        if color.alpha == 0 {
            return;
        }
        let x = |v: f32| ((v * self.width as f32 / 640.0 + 0.5) as usize).min(self.width);
        let y = |v: f32| ((v * self.height as f32 / 480.0 + 0.5) as usize).min(self.height);
        let (left, right) = (x(r.x), x(r.right()));
        if left >= right {
            return;
        }
        let [luma, cb, cr] = xfb_rgb::rgb_to_ycbcr([color.red, color.green, color.blue]);
        let solid = u32::from_be_bytes([luma, cb, luma, cr]);
        let start = left / 2;
        let end = right.div_ceil(2);
        for row in y(r.y)..y(r.bottom()) {
            let offset = row * self.stride;
            for (i, dst) in self.words[offset + start..offset + end]
                .iter_mut()
                .enumerate()
            {
                let px = (start + i) * 2;
                let first = px >= left;
                let second = px + 1 < right;
                if first && second && color.alpha == 255 {
                    *dst = solid;
                    continue;
                }
                let [a, u, b, v] = dst.to_be_bytes();
                let alpha = u32::from(color.alpha);
                let chroma = if first && second {
                    alpha
                } else {
                    alpha.div_ceil(2)
                };
                *dst = u32::from_be_bytes([
                    if first { mix(a, luma, alpha) } else { a },
                    mix(u, cb, chroma),
                    if second { mix(b, luma, alpha) } else { b },
                    mix(v, cr, chroma),
                ]);
            }
        }
    }

    fn draw_text(
        &mut self,
        mut x: f32,
        y: f32,
        text: &str,
        scale: f32,
        color: Color,
        centered: bool,
    ) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        // Preserve one pixel per glyph cell for small labels.
        let cell = scale.max(1.0);
        if centered {
            x -= (text.chars().count() as f32 * 6.0 - 1.0) * cell / 2.0;
        }
        for ch in text.chars() {
            for (line, bits) in ogc_ui::glyph_rows(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) != 0 {
                        self.fill(
                            rect(x + col as f32 * cell, y + line as f32 * cell, cell, cell),
                            color,
                        );
                    }
                }
            }
            x += cell * 6.0;
        }
    }
}

fn mix(old: u8, new: u8, alpha: u32) -> u8 {
    ((u32::from(old) * (255 - alpha) + u32::from(new) * alpha + 127) / 255) as u8
}
