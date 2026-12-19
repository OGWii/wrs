//! `RFL_Res.dat` archive parsing, texture decoding, and PowerPC SD file loading.
//!
//! Port of HBC Reborn's `sdk/mii/miidraw.c` resource and texture decoders.

use alloc::alloc::{Layout, alloc_zeroed, dealloc};
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};
use core::ptr::NonNull;

use crate::error::{MiiError, MiiResult};
use crate::face::MiiTex;

/// Default path to `RFL_Res.dat` on SD storage.
pub const MII_RES_PATH: &str = "sd:/mii/RFL_Res.dat";

/// Number of sub-archives inside `RFL_Res.dat`.
pub const MII_RES_ARCHIVES: usize = 18;

/// Minimum `RFL_Res.dat` version accepted by RFL (`0x39D`).
pub const MII_RES_MIN_VERSION: u16 = 0x39D;

/// Maximum accepted resource or body file size (16 MiB).
pub const MII_RES_MAX_SIZE: usize = 0x100_0000;

/// Maximum decoded texture dimension in pixels.
pub const MII_TEX_MAX_DIM: usize = 1024;

/// RFL sub-archive IDs in `RFL_Res.dat` (`RFLiArcID`).
pub const A_BEARD: usize = 0;
pub const A_EYE: usize = 1;
pub const A_EYEBROW: usize = 2;
pub const A_FACELINE: usize = 3;
pub const A_FACETEX: usize = 4;
pub const A_FOREHEAD: usize = 5;
pub const A_GLASS: usize = 6;
pub const A_GLASSTEX: usize = 7;
pub const A_HAIR: usize = 8;
pub const A_MASK: usize = 9;
pub const A_MOLE: usize = 10;
pub const A_MOUTH: usize = 11;
pub const A_MUSTACHE: usize = 12;
pub const A_NOSE: usize = 13;
pub const A_NLINE: usize = 14;
pub const A_NLINETEX: usize = 15;
pub const A_CAP: usize = 16;
pub const A_CAPTEX: usize = 17;

/// 32-byte aligned owned byte buffer for Wii GX DMA transfers.
#[derive(Debug)]
pub(crate) struct AlignedBuf {
    ptr: NonNull<u8>,
    len: usize,
    layout: Layout,
}

// SAFETY: `AlignedBuf` uniquely owns its heap allocation and does not alias.
unsafe impl Send for AlignedBuf {}
// SAFETY: `AlignedBuf` allows shared immutable access only via `&[u8]`.
unsafe impl Sync for AlignedBuf {}

impl AlignedBuf {
    /// Allocates `len` zeroed bytes aligned to 32 bytes (minimum 32-byte allocation).
    pub(crate) fn new_zeroed(len: usize) -> MiiResult<Self> {
        let alloc_len = len.max(32);
        let layout = Layout::from_size_align(alloc_len, 32).map_err(|_| MiiError::Mem)?;
        // SAFETY: `layout` has non-zero size and power-of-two alignment 32.
        let raw = unsafe { alloc_zeroed(layout) };
        let ptr = NonNull::new(raw).ok_or(MiiError::Mem)?;
        Ok(Self { ptr, len, layout })
    }

    /// Allocates a 32-byte aligned buffer padded to a 32-byte multiple and copies `src`.
    pub(crate) fn copy_padded(src: &[u8]) -> MiiResult<Self> {
        let padded = (src.len() + 31) & !31;
        let mut buf = Self::new_zeroed(padded)?;
        if !src.is_empty() {
            buf[..src.len()].copy_from_slice(src);
        }
        #[cfg(target_arch = "powerpc")]
        if !buf.is_empty() {
            // SAFETY: `buf` is 32-byte aligned and valid for `buf.len()` bytes.
            unsafe {
                ogc_cache::dc_flush_range(buf.as_ptr().cast(), buf.len() as u32);
            }
        }
        Ok(buf)
    }

    /// Flushes the CPU data cache for this buffer on PowerPC.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn dc_flush(&self) {
        if !self.is_empty() {
            // SAFETY: `self.ptr` is 32-byte aligned and valid for `self.len` bytes.
            unsafe {
                ogc_cache::dc_flush_range(self.as_ptr().cast(), self.len() as u32);
            }
        }
    }
}

impl Clone for AlignedBuf {
    fn clone(&self) -> Self {
        let mut copy = Self::new_zeroed(self.len).expect("AlignedBuf clone allocation");
        copy.copy_from_slice(self);
        copy
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: `self.ptr` is valid for `self.len` initialized bytes.
        unsafe { core::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: `self.ptr` is uniquely owned and valid for `self.len` bytes.
        unsafe { core::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: `self.ptr` was allocated with `self.layout` via `alloc_zeroed`.
        unsafe {
            dealloc(self.ptr.as_ptr(), self.layout);
        }
    }
}

/// Validated `RFL_Res.dat` archive index and backing data.
#[derive(Clone, Debug)]
pub struct MiiResource {
    data: Vec<u8>,
    version: u16,
    arc: [u32; MII_RES_ARCHIVES],
    base: [u32; MII_RES_ARCHIVES],
    count: [u16; MII_RES_ARCHIVES],
}

#[inline]
pub(crate) fn be16(bytes: &[u8], at: usize) -> MiiResult<u16> {
    let end = at.checked_add(2).ok_or(MiiError::Format)?;
    let slice = bytes.get(at..end).ok_or(MiiError::Format)?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

#[inline]
pub(crate) fn bes16(bytes: &[u8], at: usize) -> MiiResult<i16> {
    Ok(be16(bytes, at)? as i16)
}

#[inline]
pub(crate) fn be32(bytes: &[u8], at: usize) -> MiiResult<u32> {
    let end = at.checked_add(4).ok_or(MiiError::Format)?;
    let slice = bytes.get(at..end).ok_or(MiiError::Format)?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
pub(crate) fn bef32(bytes: &[u8], at: usize) -> MiiResult<f32> {
    Ok(f32::from_bits(be32(bytes, at)?))
}

#[inline]
pub(crate) fn x5(v: u16) -> u8 {
    ((v << 3) | (v >> 2)) as u8
}

#[inline]
pub(crate) fn x3(v: u16) -> u8 {
    ((v << 5) | (v << 2) | (v >> 1)) as u8
}

#[cfg(target_arch = "powerpc")]
type RawTexture<'a> = (u8, u16, u16, u8, u8, &'a [u8]);

impl MiiResource {
    /// Parses and validates an `RFL_Res.dat` image by taking ownership of `data`.
    pub fn attach_owned(data: Vec<u8>) -> MiiResult<Self> {
        let size = data.len();
        if !(4 + 4 * MII_RES_ARCHIVES..=MII_RES_MAX_SIZE).contains(&size) {
            return Err(MiiError::Format);
        }
        let num_arcs = be16(&data, 0)? as usize;
        let version = be16(&data, 2)?;
        if num_arcs != MII_RES_ARCHIVES || version < MII_RES_MIN_VERSION {
            return Err(MiiError::Format);
        }

        let mut arc = [0u32; MII_RES_ARCHIVES];
        let mut base_arr = [0u32; MII_RES_ARCHIVES];
        let mut count_arr = [0u16; MII_RES_ARCHIVES];
        let mut end_arr = [0usize; MII_RES_ARCHIVES];

        for i in 0..MII_RES_ARCHIVES {
            let at = be32(&data, 4 + 4 * i)? as usize;
            if at < 4 + 4 * MII_RES_ARCHIVES || at > size - 4 {
                return Err(MiiError::Format);
            }
            let n = usize::from(be16(&data, at)?);
            let table_bytes = (n + 1).checked_mul(4).ok_or(MiiError::Format)?;
            let base = at
                .checked_add(4)
                .and_then(|v| v.checked_add(table_bytes))
                .ok_or(MiiError::Format)?;
            if base > size {
                return Err(MiiError::Format);
            }
            let mut prev = 0usize;
            for k in 0..=n {
                let off = be32(&data, at + 4 + 4 * k)? as usize;
                if off < prev || off > size - base {
                    return Err(MiiError::Format);
                }
                prev = off;
            }
            arc[i] = at as u32;
            base_arr[i] = base as u32;
            count_arr[i] = n as u16;
            end_arr[i] = base + prev;
        }

        // Reject duplicate archive offsets or data ranges overlapping later archives.
        for (i, (&at_i_u32, &end_i)) in arc.iter().zip(end_arr.iter()).enumerate() {
            let at_i = at_i_u32 as usize;
            for (j, &at_j_u32) in arc.iter().enumerate() {
                if i == j {
                    continue;
                }
                let at_j = at_j_u32 as usize;
                if at_j == at_i || (at_j > at_i && end_i > at_j) {
                    return Err(MiiError::Format);
                }
            }
        }

        Ok(Self {
            data,
            version,
            arc,
            base: base_arr,
            count: count_arr,
        })
    }

    /// Validates and attaches a copy of `data` as an `MiiResource`.
    pub fn attach(data: &[u8]) -> MiiResult<Self> {
        if data.len() > MII_RES_MAX_SIZE {
            return Err(MiiError::Format);
        }
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(data.len())
            .map_err(|_| MiiError::Mem)?;
        owned.extend_from_slice(data);
        Self::attach_owned(owned)
    }

    /// Reads and validates `RFL_Res.dat` from Wii SD storage (`None` uses `MII_RES_PATH`).
    #[cfg(target_arch = "powerpc")]
    pub fn load(path: Option<&str>) -> MiiResult<Self> {
        let bytes = read_sd_file(path.unwrap_or(MII_RES_PATH), MII_RES_MAX_SIZE)?;
        Self::attach_owned(bytes)
    }

    /// Returns the archive format version (`>= 0x39D`).
    pub fn version(&self) -> u16 {
        self.version
    }

    /// Returns the raw archive bytes.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Returns the number of files in sub-archive `arc` (or `0` if out of range).
    pub fn arc_count(&self, arc: usize) -> usize {
        self.count.get(arc).copied().map_or(0, usize::from)
    }

    /// Returns `true` when all minimum face-rendering sub-archives have expected counts.
    pub fn has_face_assets(&self) -> bool {
        [
            (A_EYE, 50),
            (A_EYEBROW, 24),
            (A_FACELINE, 8),
            (A_FACETEX, 12),
            (A_HAIR, 72),
            (A_MASK, 8),
            (A_MOUTH, 25),
            (A_NOSE, 12),
        ]
        .into_iter()
        .all(|(id, min_count)| self.arc_count(id) >= min_count)
    }

    /// Returns the raw bytes for file `idx` in sub-archive `arc`.
    pub fn file(&self, arc: usize, idx: usize) -> MiiResult<&[u8]> {
        if arc >= MII_RES_ARCHIVES || idx >= usize::from(self.count[arc]) {
            return Err(MiiError::Invalid);
        }
        let at = self.arc[arc] as usize;
        let base = self.base[arc] as usize;
        let start = base
            .checked_add(be32(&self.data, at + 4 + 4 * idx)? as usize)
            .ok_or(MiiError::Format)?;
        let end = base
            .checked_add(be32(&self.data, at + 4 + 4 * (idx + 1))? as usize)
            .ok_or(MiiError::Format)?;
        self.data.get(start..end).ok_or(MiiError::Format)
    }

    /// Decodes a texture entry from sub-archive `arc` at index `idx`.
    pub fn texture(&self, arc: usize, idx: usize) -> MiiResult<MiiTex> {
        let bytes = self.file(arc, idx)?;
        decode_rfl_texture(bytes)
    }

    /// Returns `(gx_fmt, width, height, wrap_s, wrap_t, pixel_bytes)` for raw GX upload.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn texture_raw(&self, arc: usize, idx: usize) -> MiiResult<RawTexture<'_>> {
        let bytes = self.file(arc, idx)?;
        let hdr = parse_rfl_tex_header(bytes)?;
        let pixels = bytes
            .get(hdr.image..hdr.image + hdr.need)
            .ok_or(MiiError::Format)?;
        Ok((hdr.fmt, hdr.w, hdr.h, hdr.wrap_s, hdr.wrap_t, pixels))
    }
}

/// Validates and attaches `data` as an `MiiResource`.
pub fn mii_res_attach(data: &[u8]) -> MiiResult<MiiResource> {
    MiiResource::attach(data)
}

/// Reads and validates `RFL_Res.dat` from Wii SD storage (`None` uses `MII_RES_PATH`).
#[cfg(target_arch = "powerpc")]
pub fn mii_res_load(path: Option<&str>) -> MiiResult<MiiResource> {
    MiiResource::load(path)
}

struct TexHeader {
    fmt: u8,
    w: u16,
    h: u16,
    bw: usize,
    bh: usize,
    bits: usize,
    wrap_s: u8,
    wrap_t: u8,
    image: usize,
    need: usize,
}

fn parse_rfl_tex_header(bytes: &[u8]) -> MiiResult<TexHeader> {
    if bytes.len() < 0x20 {
        return Err(MiiError::Format);
    }
    let fmt = bytes[0];
    let w = be16(bytes, 2)?;
    let h = be16(bytes, 4)?;
    let image = be32(bytes, 0x1C)? as usize;
    let (bw, bh, bits) = match fmt {
        0 => (8usize, 8usize, 4usize),
        1 => (8, 4, 8),
        2 => (8, 4, 8),
        3 => (4, 4, 16),
        5 => (4, 4, 16),
        6 => (4, 4, 32),
        14 => (8, 8, 4),
        _ => return Err(MiiError::Format),
    };
    let wi = usize::from(w);
    let hi = usize::from(h);
    if wi == 0 || hi == 0 || wi > MII_TEX_MAX_DIM || hi > MII_TEX_MAX_DIM {
        return Err(MiiError::Format);
    }
    let blocks = wi
        .div_ceil(bw)
        .checked_mul(hi.div_ceil(bh))
        .ok_or(MiiError::Format)?;
    let block_bytes = bw * bh * bits / 8;
    let need = blocks.checked_mul(block_bytes).ok_or(MiiError::Format)?;
    if image < 0x20 || image > bytes.len() || need > bytes.len() - image {
        return Err(MiiError::Format);
    }
    Ok(TexHeader {
        fmt,
        w,
        h,
        bw,
        bh,
        bits,
        wrap_s: if bytes[6] <= 2 { bytes[6] } else { 0 },
        wrap_t: if bytes[7] <= 2 { bytes[7] } else { 0 },
        image,
        need,
    })
}

/// Decodes a BTI-like RFL texture into linear RGBA8.
///
/// Supports GX formats `0` (I4), `1` (I8), `2` (IA4), `3` (IA8), `5` (RGB5A3),
/// `6` (RGBA8), and `14` (CMPR).
pub fn decode_rfl_texture(bytes: &[u8]) -> MiiResult<MiiTex> {
    let hdr = parse_rfl_tex_header(bytes)?;
    let wi = usize::from(hdr.w);
    let hi = usize::from(hdr.h);
    let data = &bytes[hdr.image..hdr.image + hdr.need];

    let rgba_len = wi
        .checked_mul(hi)
        .and_then(|v| v.checked_mul(4))
        .ok_or(MiiError::Format)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(rgba_len)
        .map_err(|_| MiiError::Mem)?;
    rgba.resize(rgba_len, 0);

    let tile_bytes = hdr.bw * hdr.bh * hdr.bits / 8;
    let mut at = 0usize;

    if hdr.fmt == 14 {
        // CMPR: 8x8 tiles made of four 4x4 DXT1 sub-blocks (2x2 layout).
        for by in (0..hi).step_by(8) {
            for bx in (0..wi).step_by(8) {
                let tile = &data[at..at + 32];
                for sb in 0..4 {
                    let sbx = bx + (sb & 1) * 4;
                    let sby = by + (sb >> 1) * 4;
                    let sub = &tile[sb * 8..sb * 8 + 8];
                    let c0 = u16::from_be_bytes([sub[0], sub[1]]);
                    let c1 = u16::from_be_bytes([sub[2], sub[3]]);
                    let pal = cmpr_palette(c0, c1);
                    for py in 0..4 {
                        let row = sub[4 + py];
                        for px in 0..4 {
                            let x = sbx + px;
                            let y = sby + py;
                            if x < wi && y < hi {
                                let code = usize::from((row >> (6 - 2 * px)) & 3);
                                let dst = 4 * (y * wi + x);
                                rgba[dst..dst + 4].copy_from_slice(&pal[code]);
                            }
                        }
                    }
                }
                at += 32;
            }
        }
    } else {
        for by in (0..hi).step_by(hdr.bh) {
            for bx in (0..wi).step_by(hdr.bw) {
                let tile = &data[at..at + tile_bytes];
                for k in 0..(hdr.bw * hdr.bh) {
                    let x = bx + k % hdr.bw;
                    let y = by + k / hdr.bw;
                    if x >= wi || y >= hi {
                        continue;
                    }
                    let p: [u8; 4] = match hdr.fmt {
                        0 => {
                            let shift = if k % 2 == 0 { 4 } else { 0 };
                            let v = (tile[k / 2] >> shift) & 15;
                            [v * 17; 4]
                        }
                        1 => [tile[k]; 4],
                        2 => {
                            let v = tile[k];
                            let i = (v & 15) * 17;
                            let a = (v >> 4) * 17;
                            [i, i, i, a]
                        }
                        3 => {
                            let i = tile[2 * k + 1];
                            let a = tile[2 * k];
                            [i, i, i, a]
                        }
                        5 => {
                            let v = u16::from_be_bytes([tile[2 * k], tile[2 * k + 1]]);
                            if v & 0x8000 != 0 {
                                [x5((v >> 10) & 31), x5((v >> 5) & 31), x5(v & 31), 255]
                            } else {
                                [
                                    (((v >> 8) & 15) * 17) as u8,
                                    (((v >> 4) & 15) * 17) as u8,
                                    ((v & 15) * 17) as u8,
                                    x3((v >> 12) & 7),
                                ]
                            }
                        }
                        6 => {
                            // RGBA8: 32 bytes AR then 32 bytes GB.
                            [
                                tile[2 * k + 1],
                                tile[32 + 2 * k],
                                tile[32 + 2 * k + 1],
                                tile[2 * k],
                            ]
                        }
                        _ => return Err(MiiError::Format),
                    };
                    let dst = 4 * (y * wi + x);
                    rgba[dst..dst + 4].copy_from_slice(&p);
                }
                at += tile_bytes;
            }
        }
    }

    Ok(MiiTex {
        w: hdr.w,
        h: hdr.h,
        wrap_s: hdr.wrap_s,
        wrap_t: hdr.wrap_t,
        rgba,
        #[cfg(target_arch = "powerpc")]
        gx: None,
        #[cfg(target_arch = "powerpc")]
        obj: Default::default(),
        shared: None,
    })
}

fn rgb565_to_rgba(c: u16) -> [u8; 4] {
    let r = x5((c >> 11) & 31);
    let g = (((c >> 5) & 63) << 2 | ((c >> 5) & 63) >> 4) as u8;
    let b = x5(c & 31);
    [r, g, b, 255]
}

fn cmpr_palette(c0: u16, c1: u16) -> [[u8; 4]; 4] {
    let p0 = rgb565_to_rgba(c0);
    let p1 = rgb565_to_rgba(c1);
    if c0 > c1 {
        let p2 = [
            ((2 * u16::from(p0[0]) + u16::from(p1[0])) / 3) as u8,
            ((2 * u16::from(p0[1]) + u16::from(p1[1])) / 3) as u8,
            ((2 * u16::from(p0[2]) + u16::from(p1[2])) / 3) as u8,
            255,
        ];
        let p3 = [
            ((u16::from(p0[0]) + 2 * u16::from(p1[0])) / 3) as u8,
            ((u16::from(p0[1]) + 2 * u16::from(p1[1])) / 3) as u8,
            ((u16::from(p0[2]) + 2 * u16::from(p1[2])) / 3) as u8,
            255,
        ];
        [p0, p1, p2, p3]
    } else {
        let p2 = [
            ((u16::from(p0[0]) + u16::from(p1[0])) / 2) as u8,
            ((u16::from(p0[1]) + u16::from(p1[1])) / 2) as u8,
            ((u16::from(p0[2]) + u16::from(p1[2])) / 2) as u8,
            255,
        ];
        [p0, p1, p2, [0, 0, 0, 0]]
    }
}

/// Reads an entire file from mounted Wii storage (`sd:/...`) via newlib devoptab.
#[cfg(target_arch = "powerpc")]
pub(crate) fn read_sd_file(path: &str, max_size: usize) -> MiiResult<Vec<u8>> {
    use core::ffi::{c_char, c_void};

    const O_RDONLY: i32 = 0;
    const SEEK_SET: i32 = 0;
    const SEEK_END: i32 = 2;
    const ENOENT: i32 = 2;
    const ENOTDIR: i32 = 20;
    const ENODEV: i32 = 19;

    #[repr(C)]
    struct Devoptab {
        name: *const c_char,
        struct_size: usize,
        open_r: Option<unsafe extern "C" fn(*mut u8, *mut c_void, *const c_char, i32, i32) -> i32>,
        close_r: Option<unsafe extern "C" fn(*mut u8, *mut c_void) -> i32>,
        write_r: Option<unsafe extern "C" fn(*mut u8, *mut c_void, *const c_char, usize) -> isize>,
        read_r: Option<unsafe extern "C" fn(*mut u8, *mut c_void, *mut c_char, usize) -> isize>,
        seek_r: Option<unsafe extern "C" fn(*mut u8, *mut c_void, i64, i32) -> i64>,
    }

    unsafe extern "C" {
        fn GetDeviceOpTab(name: *const c_char) -> *const Devoptab;
        fn __getreent() -> *mut u8;
    }

    if path.is_empty() || path.as_bytes().contains(&0) {
        return Err(MiiError::Arg);
    }
    let mut cpath = Vec::new();
    cpath
        .try_reserve_exact(path.len() + 1)
        .map_err(|_| MiiError::Mem)?;
    cpath.extend_from_slice(path.as_bytes());
    cpath.push(0);

    // SAFETY: `cpath` is NUL-terminated; `GetDeviceOpTab` returns a static devoptab pointer or NULL.
    let dot = unsafe { GetDeviceOpTab(cpath.as_ptr().cast()) };
    if dot.is_null() {
        return Err(MiiError::NoFile);
    }
    // SAFETY: `dot` is a valid non-null devoptab entry from `ogc-sysbase`.
    let (struct_size, open_r, close_r, read_r, seek_r) = unsafe {
        (
            (*dot).struct_size,
            (*dot).open_r.ok_or(MiiError::NoFile)?,
            (*dot).close_r.ok_or(MiiError::NoFile)?,
            (*dot).read_r.ok_or(MiiError::NoFile)?,
            (*dot).seek_r.ok_or(MiiError::NoFile)?,
        )
    };

    // SAFETY: `__getreent()` returns the active thread's initialized newlib `_reent`.
    let reent = unsafe { __getreent() };
    let layout = Layout::from_size_align(struct_size.max(1), 8).map_err(|_| MiiError::Mem)?;
    // SAFETY: `layout` has non-zero size and power-of-two alignment 8.
    let file_struct = unsafe { alloc_zeroed(layout) }.cast::<c_void>();
    if file_struct.is_null() {
        return Err(MiiError::Mem);
    }

    let read_errno = |r: *mut u8| -> i32 {
        if r.is_null() {
            0
        } else {
            // SAFETY: `_errno` is the first `i32` field of newlib's `struct _reent`.
            unsafe { r.cast::<i32>().read() }
        }
    };
    let clear_errno = |r: *mut u8| {
        if !r.is_null() {
            // SAFETY: `_errno` is the first `i32` field of newlib's `struct _reent`.
            unsafe { r.cast::<i32>().write(0) };
        }
    };

    clear_errno(reent);
    // SAFETY: `reent`, `file_struct`, and `cpath` are valid for the duration of `open_r`.
    let rc = unsafe { open_r(reent, file_struct, cpath.as_ptr().cast(), O_RDONLY, 0o666) };
    if rc == -1 {
        let err = read_errno(reent);
        // SAFETY: `file_struct` was allocated with `layout` and `open_r` failed.
        unsafe { dealloc(file_struct.cast(), layout) };
        return Err(
            if err == ENOENT || err == ENOTDIR || err == ENODEV || err == 0 {
                MiiError::NoFile
            } else {
                MiiError::Io
            },
        );
    }

    let mut out = Vec::new();
    let result = (|| -> MiiResult<()> {
        // SAFETY: `file_struct` is an open handle from `open_r`.
        let end = unsafe { seek_r(reent, file_struct, 0, SEEK_END) };
        if end <= 0 || end as usize > max_size {
            return Err(MiiError::Format);
        }
        let len = end as usize;
        // SAFETY: `file_struct` is valid and open.
        if unsafe { seek_r(reent, file_struct, 0, SEEK_SET) } < 0 {
            return Err(MiiError::Io);
        }
        out.try_reserve_exact(len).map_err(|_| MiiError::Mem)?;
        out.resize(len, 0);
        let mut offset = 0usize;
        while offset < len {
            clear_errno(reent);
            // SAFETY: `out[offset..]` is writable for `len - offset` bytes.
            let got = unsafe {
                read_r(
                    reent,
                    file_struct,
                    out[offset..].as_mut_ptr().cast(),
                    len - offset,
                )
            };
            if got <= 0 {
                return Err(MiiError::Io);
            }
            offset += got as usize;
        }
        Ok(())
    })();

    // SAFETY: `file_struct` was opened above and must be closed and freed.
    unsafe {
        let _ = close_r(reent, file_struct);
        dealloc(file_struct.cast(), layout);
    }
    result.map(|()| out)
}
