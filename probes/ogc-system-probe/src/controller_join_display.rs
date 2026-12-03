//! Framebuffer presentation for the controller lobby.

use alloc::vec::Vec;
use ogc_controller::ControllerKind;
use ogc_ui::{Color, Rect, glyph_rows};
use ogc_video as video;

use super::kind_name;
use crate::controller_join_state::JoinMenu;

const DARK: Color = Color::rgb(23, 34, 48);
const HEADER: Color = Color::rgb(35, 53, 70);
const PAPER: Color = Color::rgb(232, 239, 238);
const INK: Color = Color::rgb(28, 47, 60);
const MUTED: Color = Color::rgb(82, 105, 116);
const PALE: Color = Color::rgb(186, 205, 217);
const WHITE: Color = Color::rgb(250, 253, 252);
const OUTLINE: Color = Color::rgb(159, 176, 182);
const ACCENT: Color = Color::rgb(10, 99, 113);
const GOLD: Color = Color::rgb(243, 190, 75);

pub(super) struct LobbyDisplay {
    pixels: Vec<u8>,
    viewport: Rect,
}

impl LobbyDisplay {
    pub(super) fn new() -> Option<Self> {
        let (mut columns, mut rows) = (0, 0);
        video::console_get_metrics(&mut columns, &mut rows);
        let width = u16::try_from(columns.checked_mul(8)?).ok()?;
        let height = u16::try_from(rows.checked_mul(16)?).ok()?;
        if width < 320 || height < 240 {
            return None;
        }
        let len = usize::from(width) * usize::from(height) * 4;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        pixels.resize(len, 0);
        Some(Self {
            pixels,
            viewport: Rect::new(0, 0, width, height),
        })
    }

    // Scale the layout from a 640 × 480 design grid to the console safe area.
    fn bounds(&self, rect: Rect) -> Rect {
        let scale =
            |value, actual, reference| (u32::from(value) * u32::from(actual) / reference) as u16;
        let left = scale(rect.x, self.viewport.width, 640);
        let top = scale(rect.y, self.viewport.height, 480);
        let right = scale(rect.x + rect.width, self.viewport.width, 640);
        let bottom = scale(rect.y + rect.height, self.viewport.height, 480);
        Rect::new(left, top, right - left, bottom - top)
    }

    fn fill_pixels(&mut self, rect: Rect, color: Color) {
        if rect.x >= self.viewport.width || rect.y >= self.viewport.height {
            return;
        }
        let stride = usize::from(self.viewport.width) * 4;
        let first = usize::from(rect.x) * 4;
        let end = usize::from(rect.x.saturating_add(rect.width).min(self.viewport.width)) * 4;
        let bottom = rect.y.saturating_add(rect.height).min(self.viewport.height);
        let rgba = [color.red, color.green, color.blue, color.alpha];
        for y in rect.y..bottom {
            let row = usize::from(y) * stride;
            for pixel in self.pixels[row + first..row + end].as_chunks_mut::<4>().0 {
                *pixel = rgba;
            }
        }
    }

    fn fill(&mut self, rect: Rect, color: Color) {
        self.fill_pixels(self.bounds(rect), color);
    }

    fn text(&mut self, rect: Rect, text: &str, color: Color, scale: u16) {
        let bounds = self.bounds(rect);
        let unscaled_width = 6 * text.chars().count() as u16;
        let scale = scale.min(bounds.width / unscaled_width.max(1));
        if scale == 0 {
            return;
        }
        let left = bounds.x + (bounds.width - unscaled_width * scale) / 2;
        let top = bounds.y + bounds.height.saturating_sub(7 * scale) / 2;
        for (index, character) in text.chars().enumerate() {
            let x = left + index as u16 * 6 * scale;
            for (row, bits) in glyph_rows(character).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.fill_pixels(
                            Rect::new(x + col * scale, top + row as u16 * scale, scale, scale),
                            color,
                        );
                    }
                }
            }
        }
    }

    fn key(&mut self, x: u16, y: u16, width: u16, label: &str) {
        let key = Rect::new(x, y, width, 23);
        self.fill(key, ACCENT);
        self.text(key, label, WHITE, 2)
    }

    fn cross(&mut self, x: u16, y: u16, color: Color) {
        self.fill(Rect::new(x + 3, y, 3, 9), color);
        self.fill(Rect::new(x, y + 3, 9, 3), color)
    }

    fn icon(&mut self, x: u16, y: u16, kind: ControllerKind, color: Color, detail: Color) {
        match kind {
            ControllerKind::WiiRemote => {
                self.fill(Rect::new(x + 21, y, 18, 34), color);
                self.cross(x + 25, y + 5, detail);
                self.fill(Rect::new(x + 28, y + 19, 4, 4), detail);
                self.fill(Rect::new(x + 26, y + 28, 8, 2), detail);
            }
            ControllerKind::JoyConLeft | ControllerKind::JoyConRight => {
                self.fill(Rect::new(x + 8, y + 7, 44, 20), color);
                self.fill(Rect::new(x + 12, y + 27, 36, 3), color);
                self.fill(Rect::new(x + 15, y + 14, 6, 6), detail);
                self.cross(x + 35, y + 13, detail);
            }
            _ => {
                self.fill(Rect::new(x + 7, y + 6, 46, 24), color);
                self.fill(Rect::new(x + 12, y + 3, 9, 3), color);
                self.fill(Rect::new(x + 39, y + 3, 9, 3), color);
                self.fill(Rect::new(x + 5, y + 21, 11, 13), color);
                self.fill(Rect::new(x + 44, y + 21, 11, 13), color);
                self.cross(x + 13, y + 12, detail);
                for (dx, dy) in [(40, 10), (36, 14), (44, 14), (40, 18)] {
                    self.fill(Rect::new(x + dx, y + dy, 3, 3), detail);
                }
            }
        }
    }

    pub(super) fn draw(&mut self, menu: &JoinMenu, status: &str, ready: bool) -> Result<(), i32> {
        self.fill(Rect::new(0, 0, 640, 480), DARK);
        self.fill(Rect::new(0, 0, 640, 126), HEADER);
        self.text(Rect::new(32, 26, 576, 22), "Controller Lobby", WHITE, 2);
        for (index, (kind, label)) in [
            (ControllerKind::GameCube, "GameCube auto joins"),
            (ControllerKind::WiiRemote, "Wii Remote"),
            (ControllerKind::JoyConLeft, "Joy-Con"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 96 + index as u16 * 160;
            self.icon(x + 34, 58, kind, PALE, HEADER);
            self.text(Rect::new(x, 96, 128, 18), label, WHITE, 1);
        }

        self.fill(Rect::new(0, 126, 640, 248), PAPER);
        let title = if ready {
            "Roster confirmed"
        } else {
            "Join wireless controllers"
        };
        self.text(Rect::new(32, 133, 576, 23), title, INK, 2);
        if !ready {
            for (x, width, label) in [
                (108, 104, "L + R"),
                (268, 104, "1 + 2"),
                (428, 104, "SL + SR"),
            ] {
                self.key(x, 162, width, label);
            }
        } else {
            self.text(Rect::new(32, 158, 576, 23), status, ACCENT, 2);
        }

        for (index, player) in menu.slots().iter().enumerate() {
            let x = 32 + index as u16 * 146;
            let number = ["1", "2", "3", "4"][index];
            self.fill(
                Rect::new(x, 194, 138, 137),
                if player.is_some() { ACCENT } else { OUTLINE },
            );
            self.fill(
                Rect::new(x + 2, 196, 134, 133),
                if player.is_some() { WHITE } else { PAPER },
            );
            if let Some(player) = player {
                self.text(
                    Rect::new(x + 2, 201, 134, 20),
                    ["Player 1", "Player 2", "Player 3", "Player 4"][index],
                    INK,
                    2,
                );
                self.icon(x + 39, 232, player.kind, GOLD, INK);
                self.text(
                    Rect::new(x + 2, 274, 134, 18),
                    kind_name(player.kind),
                    INK,
                    1,
                );
                self.text(Rect::new(x + 2, 298, 134, 20), "Joined", ACCENT, 2);
            } else {
                self.text(Rect::new(x + 2, 224, 134, 54), number, MUTED, 4);
                self.text(Rect::new(x + 2, 287, 134, 22), "Open", MUTED, 1);
            }
        }
        if !ready {
            self.text(
                Rect::new(32, 335, 576, 31),
                "Ready: Start / Plus / Joy-Con SL",
                INK,
                2,
            );
            self.text(Rect::new(32, 383, 576, 20), status, WHITE, 2);
            self.text(
                Rect::new(32, 405, 576, 18),
                "Up: Find Remotes   Down: Find Pads",
                PALE,
                2,
            );
            self.text(
                Rect::new(32, 427, 576, 18),
                "Leave: B / SR   Back: Home or B if empty",
                PALE,
                2,
            );
        }

        let (width, height) = (self.viewport.width, self.viewport.height);
        video::console_blit_rgba(0, 0, width, height, width, height, &self.pixels)
    }
}
