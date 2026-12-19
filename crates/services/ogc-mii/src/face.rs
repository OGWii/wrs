//! Face mask compositing, texture baking, and GX RGB5A3 tiling.
//!
//! Port of HBC Reborn's `sdk/mii/miidraw.c` face rendering pipeline (`RFL_MakeTex.c`).

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::f32::consts::PI;

use crate::error::{MiiError, MiiResult};
use crate::geometry::unpack_raw_mii;
use crate::record::{Mii, RawMii};
#[cfg(target_arch = "powerpc")]
use crate::resource::AlignedBuf;
use crate::resource::{A_EYE, A_EYEBROW, A_MOLE, A_MOUTH, A_MUSTACHE, MiiResource, x5};

pub const MII_EXPR_NORMAL: usize = 0;
pub const MII_EXPR_SMILE: usize = 1;
pub const MII_EXPR_ANGER: usize = 2;
pub const MII_EXPR_SORROW: usize = 3;
pub const MII_EXPR_SURPRISE: usize = 4;
pub const MII_EXPR_BLINK: usize = 5;
pub const MII_EXPR_OPEN_MOUTH: usize = 6;
pub const MII_EXPR_COUNT: usize = 7;

/// Bitmask for a single expression index.
#[inline]
pub const fn mii_expr_bit(expr: usize) -> u32 {
    if expr < MII_EXPR_COUNT {
        1u32 << expr
    } else {
        0
    }
}

/// Bitmask enabling all seven facial expressions.
pub const MII_EXPRS_ALL: u32 = (1u32 << MII_EXPR_COUNT) - 1;

/// Facial expressions supported by `MiiModel`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Expression {
    Normal = MII_EXPR_NORMAL,
    Smile = MII_EXPR_SMILE,
    Anger = MII_EXPR_ANGER,
    Sorrow = MII_EXPR_SORROW,
    Surprise = MII_EXPR_SURPRISE,
    Blink = MII_EXPR_BLINK,
    OpenMouth = MII_EXPR_OPEN_MOUTH,
}

impl Expression {
    /// Converts a signed integer index (`0..7`) into an `Expression`.
    pub const fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Normal),
            1 => Some(Self::Smile),
            2 => Some(Self::Anger),
            3 => Some(Self::Sorrow),
            4 => Some(Self::Surprise),
            5 => Some(Self::Blink),
            6 => Some(Self::OpenMouth),
            _ => None,
        }
    }
}

pub const MII_TEX_FACE: usize = 0;
pub const MII_TEX_CAP: usize = 1;
pub const MII_TEX_NOSELINE: usize = 2;
pub const MII_TEX_GLASS: usize = 3;
pub const MII_TEX_COUNT: usize = 4;

/// Decoded and optionally GX-uploaded texture.
#[derive(Debug, Default)]
#[cfg_attr(not(target_arch = "powerpc"), derive(Clone))]
pub struct MiiTex {
    pub w: u16,
    pub h: u16,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub rgba: Vec<u8>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) gx: Option<AlignedBuf>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) obj: ogc_gx::GxTexObj,
    pub(crate) shared: Option<Arc<SharedTexData>>,
}

#[derive(Debug)]
pub(crate) struct SharedTexData {
    pub(crate) hash: u32,
    pub(crate) bytes: SharedTexBacking,
}

#[derive(Debug)]
pub(crate) enum SharedTexBacking {
    #[cfg(not(target_arch = "powerpc"))]
    Rgba(Vec<u8>),
    #[cfg(target_arch = "powerpc")]
    Gx(AlignedBuf),
}

impl SharedTexData {
    pub(crate) fn byte_len(&self) -> u32 {
        match &self.bytes {
            #[cfg(not(target_arch = "powerpc"))]
            SharedTexBacking::Rgba(v) => v.len() as u32,
            #[cfg(target_arch = "powerpc")]
            SharedTexBacking::Gx(b) => b.len() as u32,
        }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        match &self.bytes {
            #[cfg(not(target_arch = "powerpc"))]
            SharedTexBacking::Rgba(v) => v,
            #[cfg(target_arch = "powerpc")]
            SharedTexBacking::Gx(b) => b,
        }
    }
}

#[cfg(target_arch = "powerpc")]
impl Clone for MiiTex {
    fn clone(&self) -> Self {
        let mut copy = Self {
            w: self.w,
            h: self.h,
            wrap_s: self.wrap_s,
            wrap_t: self.wrap_t,
            rgba: self.rgba.clone(),
            gx: self.gx.clone(),
            obj: self.obj,
            shared: self.shared.clone(),
        };
        // Shared textures retain the original allocation through the Arc.
        if let Some(image) = &copy.gx {
            image.dc_flush();
            // SAFETY: The clone owns this aligned image for the lifetime of its GX object.
            unsafe {
                ogc_gx::init_tex_obj_data(&mut copy.obj, image.as_ptr().cast_mut().cast());
            }
        }
        copy
    }
}

impl MiiTex {
    /// Returns the linear RGBA8 pixels when resident in CPU memory.
    pub fn rgba_pixels(&self) -> &[u8] {
        if !self.rgba.is_empty() {
            return &self.rgba;
        }
        #[cfg(not(target_arch = "powerpc"))]
        if let Some(shared) = &self.shared {
            return shared.as_slice();
        }
        &[]
    }

    /// Uploads linear RGBA8 pixels into a 32-byte aligned GX RGB5A3 buffer on PowerPC.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn upload_gx(&mut self) -> MiiResult<()> {
        if self.w == 0 || self.h == 0 {
            return Ok(());
        }
        if self.gx.is_none() && !self.rgba.is_empty() {
            let size = rgb5a3_len(self).ok_or(MiiError::Format)?;
            let mut buf = AlignedBuf::new_zeroed(size)?;
            mii_tex_rgb5a3_into(self, &mut buf);
            buf.dc_flush();
            self.gx = Some(buf);
            self.rgba.clear();
            self.rgba.shrink_to_fit();
        }
        self.init_gx_obj();
        Ok(())
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn init_gx_obj(&mut self) {
        let ptr = if let Some(gx) = &self.gx {
            gx.as_ptr() as *mut core::ffi::c_void
        } else if let Some(shared) = &self.shared {
            let SharedTexBacking::Gx(gx) = &shared.bytes;
            gx.as_ptr() as *mut core::ffi::c_void
        } else {
            return;
        };
        // SAFETY: `ptr` points to a 32-byte aligned GX_TF_RGB5A3 image buffer that outlives `obj`.
        unsafe {
            ogc_gx::init_tex_obj(
                &mut self.obj,
                ptr,
                ogc_gx::GxTexObjInit {
                    wd: self.w,
                    ht: self.h,
                    fmt: ogc_gx::GX_TF_RGB5A3,
                    wrap_s: self.wrap_s,
                    wrap_t: self.wrap_t,
                    mipmap: ogc_gx::GX_FALSE,
                },
            );
            ogc_gx::init_tex_obj_filter_mode(&mut self.obj, ogc_gx::GX_LINEAR, ogc_gx::GX_LINEAR);
        }
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn has_gx(&self) -> bool {
        self.gx.is_some() || self.shared.is_some()
    }
}

pub(crate) const SKIN_COLORS: [[u8; 3]; 6] = [
    [240, 216, 196],
    [255, 188, 128],
    [216, 136, 80],
    [255, 176, 144],
    [152, 80, 48],
    [82, 46, 28],
];

pub(crate) const HAIR_COLORS: [[u8; 3]; 8] = [
    [30, 26, 24],
    [56, 32, 21],
    [85, 38, 23],
    [112, 64, 36],
    [114, 114, 120],
    [73, 54, 26],
    [122, 89, 40],
    [193, 159, 100],
];

pub(crate) const GLASS_COLORS: [[u8; 3]; 6] = [
    [16, 16, 16],
    [96, 56, 16],
    [152, 24, 16],
    [32, 48, 96],
    [144, 88, 0],
    [96, 88, 80],
];

pub(crate) const FAV_COLORS: [[u8; 3]; 12] = [
    [184, 64, 48],
    [240, 120, 40],
    [248, 216, 32],
    [128, 200, 40],
    [0, 116, 40],
    [32, 72, 152],
    [64, 160, 216],
    [232, 96, 120],
    [112, 44, 168],
    [72, 56, 24],
    [224, 224, 224],
    [24, 24, 20],
];

const EYE_COLORS: [[u8; 3]; 6] = [
    [0, 0, 0],
    [124, 128, 128],
    [112, 80, 64],
    [112, 110, 64],
    [88, 104, 184],
    [72, 128, 104],
];

const MOUTH_COLOR0: [[u8; 3]; 3] = [[190, 78, 38], [216, 48, 40], [207, 68, 71]];
const MOUTH_COLOR1: [[u8; 3]; 3] = [[113, 42, 4], [120, 21, 16], [126, 37, 40]];
const MOLE_COLOR: [u8; 3] = [18, 15, 15];

const EYE_ROT_OFFSET: [u8; 50] = [
    29, 28, 28, 28, 29, 28, 28, 28, 29, 28, 28, 28, 28, 29, 29, 28, 28, 28, 29, 29, 28, 29, 28, 29,
    29, 28, 29, 28, 28, 29, 28, 28, 28, 29, 29, 29, 28, 28, 29, 29, 29, 28, 28, 29, 29, 29, 29, 29,
    28, 28,
];

const BROW_ROT_OFFSET: [u8; 24] = [
    26, 26, 27, 25, 26, 25, 26, 25, 28, 25, 26, 24, 27, 27, 26, 26, 25, 25, 26, 26, 27, 26, 25, 27,
];

#[inline]
pub(crate) fn pick(v: usize, n: usize) -> usize {
    if v >= n { n - 1 } else { v }
}

#[inline]
pub(crate) fn rgba_u32(c: [u8; 3]) -> u32 {
    (u32::from(c[0]) << 24) | (u32::from(c[1]) << 16) | (u32::from(c[2]) << 8) | 0xFF
}

/// Rounds an 8-bit channel to 5 bits and expands back to 8 bits, matching opaque RGB5A3.
#[inline]
pub fn opaque_channel(value: u8) -> u8 {
    x5((u16::from(value) * 31 + 127) / 255)
}

#[inline]
pub(crate) fn rgba_as5(c: [u8; 3]) -> u32 {
    rgba_u32([
        opaque_channel(c[0]),
        opaque_channel(c[1]),
        opaque_channel(c[2]),
    ])
}

/// Returns the byte size of a GX `RGB5A3` texture (`4x4` tiles of 32 bytes).
/// Returns zero if the size cannot fit in a 32-bit byte count.
pub fn mii_tex_rgb5a3_size(w: usize, h: usize) -> u32 {
    w.div_ceil(4)
        .checked_mul(h.div_ceil(4))
        .and_then(|tiles| tiles.checked_mul(32))
        .and_then(|bytes| u32::try_from(bytes).ok())
        .unwrap_or(0)
}

fn rgb5a3_len(tex: &MiiTex) -> Option<usize> {
    let w = usize::from(tex.w);
    let h = usize::from(tex.h);
    let size = mii_tex_rgb5a3_size(w, h) as usize;
    let pixels = w.checked_mul(h)?.checked_mul(4)?;
    (size != 0 && tex.rgba_pixels().len() >= pixels).then_some(size)
}

/// Encodes `tex`'s linear RGBA8 pixels into GX `RGB5A3` tiled bytes into `out`.
/// Leaves the destination unchanged if the input or output is too short.
pub fn mii_tex_rgb5a3_into(tex: &MiiTex, out: &mut [u8]) {
    if rgb5a3_len(tex).is_none_or(|size| out.len() < size) {
        return;
    }
    let w = usize::from(tex.w);
    let h = usize::from(tex.h);
    let tw = w.div_ceil(4);
    let th = h.div_ceil(4);
    let pixels = tex.rgba_pixels();
    let mut tile_off = 0usize;

    for ty in 0..th {
        for tx in 0..tw {
            for k in 0..16 {
                let x = tx * 4 + k % 4;
                let y = ty * 4 + k / 4;
                let p = if x < w && y < h {
                    let at = 4 * (y * w + x);
                    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
                } else {
                    [0, 0, 0, 0]
                };
                let a = (u16::from(p[3]) * 7 + 127) / 255;
                let v: u16 = if a == 7 {
                    0x8000
                        | (((u16::from(p[0]) * 31 + 127) / 255) << 10)
                        | (((u16::from(p[1]) * 31 + 127) / 255) << 5)
                        | ((u16::from(p[2]) * 31 + 127) / 255)
                } else {
                    (a << 12)
                        | (((u16::from(p[0]) * 15 + 127) / 255) << 8)
                        | (((u16::from(p[1]) * 15 + 127) / 255) << 4)
                        | ((u16::from(p[2]) * 15 + 127) / 255)
                };
                let dst = tile_off + 2 * k;
                out[dst..dst + 2].copy_from_slice(&v.to_be_bytes());
            }
            tile_off += 32;
        }
    }
}

/// Encodes `tex` into GX `RGB5A3` tiled bytes and returns the resulting `Vec<u8>`.
/// Returns an empty vector for incomplete pixels or allocation failure.
pub fn mii_tex_rgb5a3(tex: &MiiTex) -> Vec<u8> {
    let Some(size) = rgb5a3_len(tex) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if out.try_reserve_exact(size).is_err() {
        return out;
    }
    out.resize(size, 0);
    mii_tex_rgb5a3_into(tex, &mut out);
    out
}

/// Bakes TEV-colored RFL textures (`FACETEX`, `CAPTEX`, `NOSELINETEX`, `GLASSTEX`)
/// into plain RGBA8 pixels.
pub(crate) fn bake_texture(tex: &mut MiiTex, kind: usize, c: [u8; 3]) {
    for p in tex.rgba.as_chunks_mut::<4>().0 {
        let (r, g, b, a) = (
            u16::from(p[0]),
            u16::from(p[1]),
            u16::from(p[2]),
            u16::from(p[3]),
        );
        match kind {
            MII_TEX_FACE => {
                let src = [r, a, b];
                for k in 0..3 {
                    p[k] = ((u16::from(c[k]) * (255 - g) + src[k] * g) / 255) as u8;
                }
                p[3] = 255;
            }
            MII_TEX_CAP => {
                for k in 0..3 {
                    p[k] = (u32::from(c[k]) * u32::from(255 + r) / 510) as u8;
                }
                p[3] = 255;
            }
            MII_TEX_NOSELINE => {
                p[0] = 0;
                p[1] = 0;
                p[2] = 0;
                p[3] = r as u8;
            }
            _ => {
                for k in 0..3 {
                    p[k] = (u16::from(c[k]) * r / 255) as u8;
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PartKind {
    Eye,
    Mouth,
    Flat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PartOrigin {
    Center,
    Right,
    Left,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FacePart {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    pub origin: PartOrigin,
    pub kind: PartKind,
    pub tex_slot: usize, // 0: eye, 1: brow, 2: mouth, 3: mustache, 4: mole
    pub c0: [f32; 3],
    pub c1: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ExprFace {
    pub eye_type: usize,
    pub eye_rot: i32,
    pub brow_rot: i32,
    pub brow_y: i32,
    pub mouth_type: usize,
}

#[inline]
fn clampi(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

pub(crate) fn expression(m: &Mii, expr: usize) -> ExprFace {
    let base = i32::from(EYE_ROT_OFFSET[pick(usize::from(m.eye_type), 50)]);
    let mut f = ExprFace {
        eye_type: usize::from(m.eye_type),
        eye_rot: i32::from(m.eye_rotate),
        brow_rot: i32::from(m.brow_rotate),
        brow_y: i32::from(m.brow_y),
        mouth_type: usize::from(m.mouth_type),
    };
    match expr {
        MII_EXPR_SMILE => {
            f.eye_type = 48;
            f.eye_rot = clampi(f.eye_rot + base - i32::from(EYE_ROT_OFFSET[48]), 0, 7);
        }
        MII_EXPR_ANGER => {
            f.brow_rot = clampi(f.brow_rot + 2, 0, 11);
            f.eye_rot = clampi(f.eye_rot + 2, 0, 7);
            f.mouth_type = 10;
        }
        MII_EXPR_SORROW => {
            f.brow_rot = clampi(f.brow_rot - 2, 0, 11);
            f.eye_rot = clampi(f.eye_rot - 2, 0, 7);
            f.mouth_type = 12;
        }
        MII_EXPR_SURPRISE => {
            f.brow_y -= 2;
            f.eye_type = 49;
            f.eye_rot = clampi(f.eye_rot + base - i32::from(EYE_ROT_OFFSET[49]), 0, 7);
        }
        MII_EXPR_BLINK => {
            f.eye_type = 26;
            f.eye_rot = clampi(f.eye_rot + base - i32::from(EYE_ROT_OFFSET[26]), 0, 7);
        }
        MII_EXPR_OPEN_MOUTH => {
            f.mouth_type = 24;
        }
        _ => {}
    }
    f
}

#[inline]
fn color3(c: [u8; 3]) -> [f32; 3] {
    [
        f32::from(c[0]) / 255.0,
        f32::from(c[1]) / 255.0,
        f32::from(c[2]) / 255.0,
    ]
}

pub(crate) fn face_layout(m: &Mii, expr: usize, size: usize) -> ([FacePart; 8], usize) {
    const UX: f32 = 0.88961464;
    const UY: f32 = 1.1600001 * 0.9276675;

    let f = expression(m, expr);
    let unit = size as f32 / 64.0;
    let eye_x = UX * f32::from(m.eye_x);
    let eye_y = 18.451525 + UY * f32::from(m.eye_y);
    let eye_w = 342.0 / 64.0 * (1.0 + 0.4 * f32::from(m.eye_scale));
    let eye_h = 288.0 / 64.0 * (1.0 + 0.4 * f32::from(m.eye_scale));
    let eye_a = 11.25 * ((f.eye_rot + i32::from(EYE_ROT_OFFSET[pick(f.eye_type, 50)])) % 32) as f32;

    let brow_x = UX * f32::from(m.brow_x);
    let brow_y = 16.549807 + UY * (f.brow_y as f32);
    let brow_w = 324.0 / 64.0 * (1.0 + 0.4 * f32::from(m.brow_scale));
    let brow_h = 288.0 / 64.0 * (1.0 + 0.4 * f32::from(m.brow_scale));
    let brow_a = 11.25
        * ((f.brow_rot + i32::from(BROW_ROT_OFFSET[pick(usize::from(m.brow_type), 24)])) % 32)
            as f32;

    let empty = FacePart {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        angle: 0.0,
        origin: PartOrigin::Center,
        kind: PartKind::Flat,
        tex_slot: 0,
        c0: [0.0; 3],
        c1: [0.0; 3],
    };
    let mut parts = [empty; 8];
    let mut n = 0usize;

    if m.mole != 0 {
        let side = (1.0 + 0.4 * f32::from(m.mole_scale)) * unit;
        parts[n] = FacePart {
            x: (17.766165 + 2.0 * UX * f32::from(m.mole_x)) * unit,
            y: (17.95986 + UY * f32::from(m.mole_y)) * unit,
            w: side,
            h: side,
            angle: 0.0,
            origin: PartOrigin::Center,
            kind: PartKind::Flat,
            tex_slot: 4,
            c0: color3(MOLE_COLOR),
            c1: [0.0; 3],
        };
        n += 1;
    }

    for i in 0..2 {
        let mut c0 = [0.0; 3];
        if f.eye_type == 9 {
            c0[0] = 1.0;
            c0[1] = 130.0 / 255.0;
        } else if f.eye_type == 20 {
            c0[1] = 1.0;
            c0[2] = 1.0;
        }
        parts[n] = FacePart {
            x: (32.0 + if i != 0 { eye_x } else { -eye_x }) * unit,
            y: eye_y * unit,
            w: eye_w * unit,
            h: eye_h * unit,
            angle: if i != 0 { 360.0 - eye_a } else { eye_a },
            origin: if i != 0 {
                PartOrigin::Left
            } else {
                PartOrigin::Right
            },
            kind: PartKind::Eye,
            tex_slot: 0,
            c0,
            c1: color3(EYE_COLORS[pick(usize::from(m.eye_color), 6)]),
        };
        n += 1;
    }

    for i in 0..2 {
        parts[n] = FacePart {
            x: (32.0 + if i != 0 { brow_x } else { -brow_x }) * unit,
            y: brow_y * unit,
            w: brow_w * unit,
            h: brow_h * unit,
            angle: if i != 0 { 360.0 - brow_a } else { brow_a },
            origin: if i != 0 {
                PartOrigin::Left
            } else {
                PartOrigin::Right
            },
            kind: PartKind::Flat,
            tex_slot: 1,
            c0: color3(HAIR_COLORS[pick(usize::from(m.brow_color), 8)]),
            c1: [0.0; 3],
        };
        n += 1;
    }

    parts[n] = FacePart {
        x: 32.0 * unit,
        y: (29.25885 + UY * f32::from(m.mouth_y)) * unit,
        w: 396.0 / 64.0 * (1.0 + 0.4 * f32::from(m.mouth_scale)) * unit,
        h: 288.0 / 64.0 * (1.0 + 0.4 * f32::from(m.mouth_scale)) * unit,
        angle: 0.0,
        origin: PartOrigin::Center,
        kind: PartKind::Mouth,
        tex_slot: 2,
        c0: color3(MOUTH_COLOR0[pick(usize::from(m.mouth_color), 3)]),
        c1: color3(MOUTH_COLOR1[pick(usize::from(m.mouth_color), 3)]),
    };
    n += 1;

    if m.mustache != 0 {
        for i in 0..2 {
            parts[n] = FacePart {
                x: 32.0 * unit,
                y: (31.763554 + UY * f32::from(m.beard_y)) * unit,
                w: 288.0 / 64.0 * (1.0 + 0.4 * f32::from(m.beard_scale)) * unit,
                h: 576.0 / 64.0 * (1.0 + 0.4 * f32::from(m.beard_scale)) * unit,
                angle: 0.0,
                origin: if i != 0 {
                    PartOrigin::Left
                } else {
                    PartOrigin::Right
                },
                kind: PartKind::Flat,
                tex_slot: 3,
                c0: color3(HAIR_COLORS[pick(usize::from(m.beard_color), 8)]),
                c1: [0.0; 3],
            };
            n += 1;
        }
    }

    (parts, n)
}

fn sample(tex: &MiiTex, s: f32, u: f32) -> [f32; 4] {
    let w = usize::from(tex.w);
    let h = usize::from(tex.h);
    let x = (s * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let y = (u * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = x as usize;
    let y0 = y as usize;
    let x1 = if x0 + 1 < w { x0 + 1 } else { x0 };
    let y1 = if y0 + 1 < h { y0 + 1 } else { y0 };
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let px = tex.rgba_pixels();

    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let a = f32::from(px[4 * (y0 * w + x0) + c]);
        let b = f32::from(px[4 * (y0 * w + x1) + c]);
        let e = f32::from(px[4 * (y1 * w + x0) + c]);
        let g = f32::from(px[4 * (y1 * w + x1) + c]);
        out[c] = ((a + (b - a) * fx) * (1.0 - fy) + (e + (g - e) * fx) * fy) / 255.0;
    }
    out
}

fn composite(buf: &mut [f32], size: usize, p: &FacePart, tex: &MiiTex) {
    const TX: f32 = 0.88961464;
    const TY: f32 = 0.9276675;

    if p.w <= 0.0 || p.h <= 0.0 {
        return;
    }
    let a = p.angle * PI / 180.0;
    let ca = libm::cosf(a);
    let sa = libm::sinf(a);
    let xo = match p.origin {
        PartOrigin::Center => -0.5,
        PartOrigin::Right => -1.0,
        PartOrigin::Left => 0.0,
    };

    let mut minx = 1e9f32;
    let mut miny = 1e9f32;
    let mut maxx = -1e9f32;
    let mut maxy = -1e9f32;
    for k in 0..4 {
        let u = (if k & 1 != 0 { 1.0 } else { 0.0 }) + xo;
        let v = if k & 2 != 0 { 0.5 } else { -0.5 };
        let lx = u * p.w;
        let ly = v * p.h;
        let sx = (lx * ca - ly * sa) * TX + p.x;
        let sy = (lx * sa + ly * ca) * TY + p.y;
        minx = minx.min(sx);
        maxx = maxx.max(sx);
        miny = miny.min(sy);
        maxy = maxy.max(sy);
    }

    let y_start = (libm::floorf(miny) as isize).max(0) as usize;
    let x_start = (libm::floorf(minx) as isize).max(0) as usize;
    let y_end = ((libm::floorf(maxy) as isize) + 1)
        .min(size as isize)
        .max(0) as usize;
    let x_end = ((libm::floorf(maxx) as isize) + 1)
        .min(size as isize)
        .max(0) as usize;

    for py in y_start..y_end {
        if py as f32 > maxy {
            break;
        }
        for px in x_start..x_end {
            if px as f32 > maxx {
                break;
            }
            let dx = (px as f32 + 0.5 - p.x) / TX;
            let dy = (py as f32 + 0.5 - p.y) / TY;
            let lx = dx * ca + dy * sa;
            let ly = -dx * sa + dy * ca;
            let u = lx / p.w;
            let v = ly / p.h;
            if u < xo || u > xo + 1.0 || !(-0.5..=0.5).contains(&v) {
                continue;
            }
            let s = match p.origin {
                PartOrigin::Left => 1.0 - u,
                PartOrigin::Right => u + 1.0,
                PartOrigin::Center => u + 0.5,
            };
            let t = v + 0.5;
            let c = sample(tex, s, t);
            let al = c[3];
            if al <= 0.0 {
                continue;
            }
            let col = match p.kind {
                PartKind::Eye => [
                    c[0] * p.c0[0] + c[2] * p.c1[0] + c[1],
                    c[0] * p.c0[1] + c[2] * p.c1[1] + c[1],
                    c[0] * p.c0[2] + c[2] * p.c1[2] + c[1],
                ],
                PartKind::Mouth => [
                    c[0] * p.c0[0] + c[1] * p.c1[0] + c[2],
                    c[0] * p.c0[1] + c[1] * p.c1[1] + c[2],
                    c[0] * p.c0[2] + c[1] * p.c1[2] + c[2],
                ],
                PartKind::Flat => p.c0,
            };
            let o = &mut buf[4 * (py * size + px)..4 * (py * size + px) + 4];
            for k in 0..3 {
                let clamped = if col[k] > 1.0 { 1.0 } else { col[k] };
                o[k] = clamped * al + o[k] * (1.0 - al);
            }
            o[3] = al + o[3] * (1.0 - al);
        }
    }
}

/// Composites the CPU face mask texture for `m` and expression `expr` at `size x size`.
pub fn make_mask(res: &MiiResource, m: &Mii, expr: usize, size: usize) -> MiiResult<MiiTex> {
    if size != 32 && size != 64 && size != 128 && size != 256 {
        return Err(MiiError::Arg);
    }
    let f = expression(m, expr);
    let eye = res.texture(A_EYE, f.eye_type)?;
    let brow = res.texture(A_EYEBROW, usize::from(m.brow_type))?;
    let mouth = res.texture(A_MOUTH, f.mouth_type)?;
    let mustache = if m.mustache != 0 {
        Some(res.texture(A_MUSTACHE, usize::from(m.mustache))?)
    } else {
        None
    };
    let mole = if m.mole != 0 {
        Some(res.texture(A_MOLE, usize::from(m.mole))?)
    } else {
        None
    };

    let pixels_len = size
        .checked_mul(size)
        .and_then(|v| v.checked_mul(4))
        .ok_or(MiiError::Mem)?;
    let mut fbuf = Vec::new();
    fbuf.try_reserve_exact(pixels_len)
        .map_err(|_| MiiError::Mem)?;
    fbuf.resize(pixels_len, 0.0f32);

    let (parts, n) = face_layout(m, expr, size);
    for p in &parts[..n] {
        let tex = match p.tex_slot {
            0 => &eye,
            1 => &brow,
            2 => &mouth,
            3 => mustache.as_ref().ok_or(MiiError::Invalid)?,
            4 => mole.as_ref().ok_or(MiiError::Invalid)?,
            _ => return Err(MiiError::Invalid),
        };
        composite(&mut fbuf, size, p, tex);
    }

    let mut rgba = Vec::new();
    rgba.try_reserve_exact(pixels_len)
        .map_err(|_| MiiError::Mem)?;
    rgba.resize(pixels_len, 0u8);
    for (dst, &val) in rgba.iter_mut().zip(fbuf.iter()) {
        let v = val * 255.0 + 0.5;
        *dst = if v > 255.0 {
            255
        } else if v < 0.0 {
            0
        } else {
            v as u8
        };
    }

    Ok(MiiTex {
        w: size as u16,
        h: size as u16,
        wrap_s: 0,
        wrap_t: 0,
        rgba,
        #[cfg(target_arch = "powerpc")]
        gx: None,
        #[cfg(target_arch = "powerpc")]
        obj: Default::default(),
        shared: None,
    })
}

/// Composites the CPU face mask texture from a raw 74-byte `RawMii` record.
pub fn make_mask_raw(
    res: &MiiResource,
    raw: &RawMii,
    expr: usize,
    size: usize,
) -> MiiResult<MiiTex> {
    let m = unpack_raw_mii(raw);
    make_mask(res, &m, expr, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiled_rgb5a3_validates_the_whole_image_before_writing() {
        assert_eq!(mii_tex_rgb5a3_size(usize::MAX, 4), 0);
        assert_eq!(mii_tex_rgb5a3_size(65535, 65535), 0);
        assert_eq!(mii_tex_rgb5a3_size(5, 4), 64);
        let mut tex = MiiTex {
            w: 1,
            h: 1,
            rgba: alloc::vec![255, 0, 0, 255],
            ..MiiTex::default()
        };
        let mut out = [17; 32];
        mii_tex_rgb5a3_into(&tex, &mut out[..31]);
        assert_eq!(out, [17; 32]);
        let copy = tex.clone();
        tex.rgba.pop();
        mii_tex_rgb5a3_into(&tex, &mut out);
        assert_eq!(out, [17; 32]);
        assert!(mii_tex_rgb5a3(&tex).is_empty());
        mii_tex_rgb5a3_into(&copy, &mut out);
        assert_eq!(&out[..2], &[0xfc, 0]);
        assert_eq!(&out[2..], &[0; 30]);
    }
}
