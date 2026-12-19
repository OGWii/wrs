//! Wii Mii Channel body loading (`BRRES` / `MDL0` / `CHR0` v3), animation
//! posing, CPU skinning, quadric LOD decimation, and shadow/FX placement.
//!
//! Port of HBC Reborn's `sdk/mii/miibody.c`.

use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::PI;

use crate::error::{MiiError, MiiResult};
use crate::face::{
    MII_EXPR_ANGER, MII_EXPR_BLINK, MII_EXPR_OPEN_MOUTH, MII_EXPR_SMILE, MII_EXPR_SORROW,
    MII_EXPR_SURPRISE,
};
use crate::geometry::mii_strips;
use crate::model::{MiiModel, MiiPose, SpinLock};
#[cfg(target_arch = "powerpc")]
use crate::resource::read_sd_file;
use crate::resource::{AlignedBuf, MII_RES_MAX_SIZE};

pub const MII_BODY_MALE_PATH: &str = "sd:/mii/maleBody.brres";
pub const MII_BODY_FEMALE_PATH: &str = "sd:/mii/femaleBody.brres";
pub const MII_BODY_BONES: usize = 32;
pub const MII_PALETTES: usize = 4;
pub const MII_BODY_ANIMS: usize = 32;
pub const MII_BODY_OBJS: usize = 8;
pub const MII_BODY_MATRICES: usize = 64;
pub const MII_POSE_MEMO: usize = 16;
pub const MII_BODY_LODS: usize = 4;

type M33 = [[f32; 3]; 3];

/// Single bone in an authored Wii body skeleton.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiiBone {
    pub name: [u8; 20],
    pub name_len: u8,
    pub parent: i32,
    pub matrix: i32,
    pub s: [f32; 3],
    pub r: [f32; 3],
    pub t: [f32; 3],
    pub bind_rot: M33,
}

impl MiiBone {
    /// Returns the bone name as a UTF-8 string slice.
    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("")
    }
}

/// One bone's CHR0 v3 animation track inside `MiiAnim`.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiiAnimTrack {
    pub code: u32,
    pub c: [f32; 9],
    /// Byte offsets into `MiiBody::data` for animated channels (`None` = constant `c`).
    pub keys: [Option<usize>; 9],
}

/// Authored CHR0 v3 animation clip.
#[derive(Clone, Debug)]
pub struct MiiAnim {
    pub name: [u8; 24],
    pub name_len: u8,
    pub frames: i32,
    pub loop_flag: bool,
    pub track: [MiiAnimTrack; MII_BODY_BONES],
    pub has: [bool; MII_BODY_BONES],
}

impl Default for MiiAnim {
    fn default() -> Self {
        Self {
            name: [0; 24],
            name_len: 0,
            frames: 0,
            loop_flag: false,
            track: [MiiAnimTrack::default(); MII_BODY_BONES],
            has: [false; MII_BODY_BONES],
        }
    }
}

impl MiiAnim {
    /// Returns the animation clip name as a UTF-8 string slice.
    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("")
    }
}

/// One MDL0 object's display list and vertex format metadata.
#[derive(Clone, Debug, Default)]
pub struct MiiBodyObj {
    pub(crate) dl: Option<AlignedBuf>,
    pub dl_size: u32,
    pub vcd: u32,
    pub mesh: usize,
    pub pos: usize,
    pub nrm: usize,
}

impl MiiBodyObj {
    /// Returns the 32-byte aligned GX display list bytes.
    pub fn dl_bytes(&self) -> &[u8] {
        self.dl.as_deref().unwrap_or(&[])
    }
}

/// One MDL0 vertex position or normal array copied for GX DMA.
#[derive(Clone, Debug, Default)]
pub struct MiiBodyArray {
    pub(crate) gx: Option<AlignedBuf>,
    pub stride: u32,
    pub fmt: u8,
    pub frac: u8,
}

impl MiiBodyArray {
    /// Returns the 32-byte aligned GX vertex array bytes.
    pub fn gx_bytes(&self) -> &[u8] {
        self.gx.as_deref().unwrap_or(&[])
    }
}

/// Coarser LOD display list set for a loaded `MiiBody`.
#[derive(Clone, Debug, Default)]
pub struct MiiBodyLod {
    pub(crate) dl: [Option<AlignedBuf>; MII_BODY_OBJS],
    pub dl_size: [u32; MII_BODY_OBJS],
    pub tris: i32,
    pub err: f32,
}

impl MiiBodyLod {
    /// Returns the display list slice for object `obj_idx`, if present.
    pub fn dl_bytes(&self, obj_idx: usize) -> Option<&[u8]> {
        self.dl.get(obj_idx)?.as_deref()
    }
}

/// I8 texture embedded in a `BRRES` body file (`env0` or `shadow`).
#[derive(Clone, Debug, Default)]
pub struct MiiBodyTex {
    pub(crate) gx: Option<AlignedBuf>,
    pub w: u16,
    pub h: u16,
}

impl MiiBodyTex {
    /// Returns `true` if the texture bytes are present.
    pub fn is_present(&self) -> bool {
        self.gx.is_some()
    }

    /// Returns the raw I8 GX-tiled texture bytes.
    pub fn gx_bytes(&self) -> &[u8] {
        self.gx.as_deref().unwrap_or(&[])
    }
}

#[derive(Clone, Copy, Debug)]
struct PoseMemoEntry {
    a: i32,
    a2: i32,
    f: f32,
    f2: f32,
    w: f32,
    r: [M33; MII_BODY_BONES],
    t: [[f32; 3]; MII_BODY_BONES],
    s: [[f32; 3]; MII_BODY_BONES],
}

impl Default for PoseMemoEntry {
    fn default() -> Self {
        Self {
            a: -2,
            a2: -2,
            f: -1.0,
            f2: 0.0,
            w: 0.0,
            r: [[[0.0; 3]; 3]; MII_BODY_BONES],
            t: [[0.0; 3]; MII_BODY_BONES],
            s: [[0.0; 3]; MII_BODY_BONES],
        }
    }
}

#[derive(Debug, Default)]
struct PoseMemoCache {
    entries: Vec<PoseMemoEntry>,
    next: usize,
    hits: u32,
    misses: u32,
}

/// Loaded Wii Mii Channel body (`maleBody.brres` or `femaleBody.brres`).
#[derive(Debug)]
pub struct MiiBody {
    pub(crate) data: Vec<u8>,
    pub nbones: usize,
    pub bone: [MiiBone; MII_BODY_BONES],
    pub head: usize,
    pub chest: Option<usize>,
    pub nverts: usize,
    pub vbone: Vec<u8>,
    pub vpos: Vec<f32>,
    pub vnrm: Vec<f32>,
    pub ntris: [usize; 2],
    pub tris: [Vec<u16>; 2],
    pub nanims: usize,
    pub anim: Vec<MiiAnim>,
    pub nobjs: usize,
    pub obj: [MiiBodyObj; MII_BODY_OBJS],
    pub pos_array: [MiiBodyArray; 8],
    pub nrm_array: [MiiBodyArray; 8],
    pub nmatrices: usize,
    pub matrix_bone: [i8; MII_BODY_MATRICES],
    pub wait_anim: i32,
    pub env: MiiBodyTex,
    pub shadow_tex: MiiBodyTex,
    pub shadow: i32,
    pub shadow_half: f32,
    pub shadow_rgb: [u8; 3],
    pub full_tris: i32,
    pub nlods: usize,
    pub lod: [MiiBodyLod; MII_BODY_LODS],
    memo: SpinLock<PoseMemoCache>,
}

struct Buf<'a> {
    d: &'a [u8],
    bad: bool,
}

impl<'a> Buf<'a> {
    fn new(d: &'a [u8]) -> Self {
        Self { d, bad: false }
    }

    #[inline]
    fn check(&mut self, at: usize, n: usize) -> bool {
        if at > self.d.len() || n > self.d.len() - at {
            self.bad = true;
            false
        } else {
            true
        }
    }

    fn rd32(&mut self, at: usize) -> u32 {
        if !self.check(at, 4) {
            return 0;
        }
        u32::from_be_bytes([self.d[at], self.d[at + 1], self.d[at + 2], self.d[at + 3]])
    }

    fn rd16(&mut self, at: usize) -> u16 {
        if !self.check(at, 2) {
            return 0;
        }
        u16::from_be_bytes([self.d[at], self.d[at + 1]])
    }

    fn rd8(&mut self, at: usize) -> u8 {
        if !self.check(at, 1) {
            return 0;
        }
        self.d[at]
    }

    fn rdf(&mut self, at: usize) -> f32 {
        f32::from_bits(self.rd32(at))
    }

    fn rdname(&mut self, at: usize) -> &'a str {
        if at >= self.d.len() {
            self.bad = true;
            return "";
        }
        if let Some(rel_end) = self.d[at..].iter().position(|&b| b == 0) {
            core::str::from_utf8(&self.d[at..at + rel_end]).unwrap_or_else(|_| {
                self.bad = true;
                ""
            })
        } else {
            self.bad = true;
            ""
        }
    }

    fn group_count(&mut self, at: usize) -> Option<usize> {
        let n = self.rd32(at.wrapping_add(4)) as usize;
        let bytes = (n + 1).checked_mul(16).and_then(|v| v.checked_add(8))?;
        if n > 4096 || !self.check(at, bytes) {
            None
        } else {
            Some(n)
        }
    }

    fn group_entry(&mut self, at: usize, i: usize) -> (&'a str, usize) {
        let e = at + 8 + 16 * (i + 1);
        let name_off = self.rd32(e + 8) as usize;
        let data_off = self.rd32(e + 12) as usize;
        let name = self.rdname(at.wrapping_add(name_off));
        (name, at.wrapping_add(data_off))
    }
}

fn copy_name<const N: usize>(src: &str) -> ([u8; N], u8) {
    let mut buf = [0u8; N];
    let n = src.len().min(N.saturating_sub(1));
    buf[..n].copy_from_slice(&src.as_bytes()[..n]);
    (buf, n as u8)
}

#[inline]
fn sane(v: f32) -> bool {
    v.is_finite() && v > -1e5 && v < 1e5
}

fn rot_xyz(deg: [f32; 3]) -> M33 {
    let x = deg[0] * PI / 180.0;
    let y = deg[1] * PI / 180.0;
    let z = deg[2] * PI / 180.0;
    let (cx, sx) = (libm::cosf(x), libm::sinf(x));
    let (cy, sy) = (libm::cosf(y), libm::sinf(y));
    let (cz, sz) = (libm::cosf(z), libm::sinf(z));

    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
}

fn mul33(a: &M33, b: &M33) -> M33 {
    let mut t = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    t
}

fn sections(ver: u32) -> Option<(usize, usize, usize, usize, usize)> {
    match ver {
        8 | 9 => Some((1, 2, 3, 8, 11)),
        10 | 11 => Some((1, 2, 3, 10, 14)),
        _ => None,
    }
}

fn array3(b: &mut Buf<'_>, at: usize, normals: bool) -> MiiResult<(Vec<f32>, MiiBodyArray)> {
    let data = at.wrapping_add(b.rd32(at + 8) as usize);
    let comp = b.rd32(at + 0x14);
    let fmt = b.rd32(at + 0x18) as usize;
    let div = b.rd8(at + 0x1C);
    let stride = usize::from(b.rd8(at + 0x1D));
    let n = usize::from(b.rd16(at + 0x1E));
    const SIZE: [usize; 5] = [1, 1, 2, 2, 4];

    if (if normals { comp != 0 } else { comp != 1 })
        || fmt > 4
        || div > 15
        || b.bad
        || stride < 3 * SIZE[fmt]
        || !b.check(data, stride * n)
    {
        return Err(MiiError::Format);
    }

    let gx = AlignedBuf::copy_padded(&b.d[data..data + stride * n])?;
    let mut out = Vec::new();
    out.try_reserve_exact(3 * n).map_err(|_| MiiError::Mem)?;
    let scale = (1u32 << div) as f32;

    for i in 0..n {
        for k in 0..3 {
            let p = data + i * stride + k * SIZE[fmt];
            let v = match fmt {
                0 => f32::from(b.rd8(p)),
                1 => f32::from(b.rd8(p) as i8),
                2 => f32::from(b.rd16(p)),
                3 => f32::from(b.rd16(p) as i16),
                _ => b.rdf(p),
            };
            let val = if fmt == 4 { v } else { v / scale };
            if !sane(val) {
                return Err(MiiError::Format);
            }
            out.push(val);
        }
    }

    Ok((
        out,
        MiiBodyArray {
            gx: Some(gx),
            stride: stride as u32,
            fmt: fmt as u8,
            frac: div,
        },
    ))
}

fn bone_named(bones: &[MiiBone], name: &str) -> Option<usize> {
    bones.iter().position(|bn| bn.name_str() == name)
}

fn read_bones(b: &mut Buf<'_>, grp: usize, body: &mut MiiBody) -> MiiResult<()> {
    let n = b.group_count(grp).ok_or(MiiError::Format)?;
    if n == 0 || n > MII_BODY_BONES {
        return Err(MiiError::Format);
    }
    let mut at = [0usize; MII_BODY_BONES];
    let mut seen = 0u32;

    for i in 0..n {
        let (name, e) = b.group_entry(grp, i);
        let idx = b.rd32(e + 0x0C) as usize;
        if idx >= n || (seen >> idx) & 1 != 0 {
            return Err(MiiError::Format);
        }
        seen |= 1u32 << idx;
        at[idx] = e;
        let bn = &mut body.bone[idx];
        let (nbuf, nlen) = copy_name::<20>(name);
        bn.name = nbuf;
        bn.name_len = nlen;
        bn.matrix = b.rd32(e + 0x10) as i32;
        for j in 0..3 {
            bn.s[j] = b.rdf(e + 0x20 + 4 * j);
            bn.r[j] = b.rdf(e + 0x2C + 4 * j);
            bn.t[j] = b.rdf(e + 0x38 + 4 * j);
            if !sane(bn.s[j]) || !sane(bn.r[j]) || !sane(bn.t[j]) {
                return Err(MiiError::Format);
            }
        }
        bn.parent = b.rd32(e + 0x5C) as i32;
    }
    if b.bad {
        return Err(MiiError::Format);
    }
    body.nbones = n;

    for i in 0..n {
        let off = body.bone[i].parent;
        body.bone[i].parent = -1;
        if off == 0 {
            continue;
        }
        let target = (at[i] as i64).wrapping_add(i64::from(off));
        for (j, &aj) in at[..n].iter().enumerate() {
            if aj as i64 == target {
                body.bone[i].parent = j as i32;
                break;
            }
        }
        if body.bone[i].parent < 0 || body.bone[i].parent >= i as i32 {
            return Err(MiiError::Format);
        }
    }

    for i in 0..n {
        let r = rot_xyz(body.bone[i].r);
        let parent = body.bone[i].parent;
        body.bone[i].bind_rot = if parent >= 0 {
            mul33(&body.bone[parent as usize].bind_rot, &r)
        } else {
            r
        };
    }

    body.head = bone_named(&body.bone[..n], "head").ok_or(MiiError::Format)?;
    body.chest = bone_named(&body.bone[..n], "chest");
    Ok(())
}

fn same_spot(body: &MiiBody, a: u16, b: u16) -> bool {
    let ai = usize::from(a);
    let bi = usize::from(b);
    body.vbone[ai] == body.vbone[bi]
        && body.vpos[3 * ai..3 * ai + 3] == body.vpos[3 * bi..3 * bi + 3]
}

struct ObjectGeometry<'a> {
    pos: &'a [f32],
    nrm: &'a [f32],
    mesh: usize,
    pv: usize,
    pn: usize,
    vcap: usize,
}

fn read_object(
    b: &mut Buf<'_>,
    o: usize,
    body: &mut MiiBody,
    geometry: ObjectGeometry<'_>,
) -> MiiResult<()> {
    let ObjectGeometry {
        pos,
        nrm,
        mesh,
        pv,
        pn,
        vcap,
    } = geometry;
    let lo = b.rd32(o + 0x0C);
    let hi = b.rd32(o + 0x10);
    let prim = o.wrapping_add(0x24).wrapping_add(b.rd32(o + 0x2C) as usize);
    let size = b.rd32(o + 0x28) as usize;

    let mut tex_mtx = 0usize;
    for i in 1..=8 {
        tex_mtx += usize::from((lo >> i) & 1 != 0);
    }
    let pos_w = match (lo >> 9) & 3 {
        2 => 1usize,
        3 => 2usize,
        _ => 0usize,
    };
    let nrm_w = match (lo >> 11) & 3 {
        2 => 1usize,
        3 => 2usize,
        _ => 0usize,
    };
    if (lo & 1) == 0
        || pos_w == 0
        || nrm_w == 0
        || ((lo >> 13) & 15) != 0
        || hi != 0
        || !b.check(prim, size)
    {
        return Err(MiiError::Format);
    }
    if body.nobjs >= MII_BODY_OBJS {
        return Err(MiiError::Format);
    }

    let mut dl = AlignedBuf::copy_padded(&b.d[prim..prim + size])?;
    let dl_size = dl.len() as u32;

    let npos = pos.len() / 3;
    let nnrm = nrm.len() / 3;
    let mut slot_bone = [-1i32; 16];
    let mut verts = 0usize;
    let mut at = prim;
    let end = prim + size;

    while at < end {
        let op = b.rd8(at);
        if op == 0 {
            at += 1;
            continue;
        }
        if op == 0x20 || op == 0x28 || op == 0x30 || op == 0x38 {
            if end - at < 5 {
                return Err(MiiError::Format);
            }
            let mid = usize::from(b.rd16(at + 1));
            if op == 0x38 || mid >= MII_BODY_MATRICES {
                return Err(MiiError::Format);
            }
            if mid >= body.nmatrices {
                body.nmatrices = mid + 1;
            }
            if op == 0x20 {
                let slot = usize::from(b.rd16(at + 3) & 0xFFF) / 12;
                if slot < 16 {
                    slot_bone[slot] = -1;
                    for (k, bone) in body.bone[..body.nbones].iter().enumerate() {
                        if bone.matrix == mid as i32 {
                            slot_bone[slot] = k as i32;
                        }
                    }
                }
            }
            at += 5;
            continue;
        }

        let kind = op & 0xF8;
        if kind == 0x90 || kind == 0x98 || kind == 0xA0 {
            if end - at < 3 {
                return Err(MiiError::Format);
            }
            let n = usize::from(b.rd16(at + 1));
            let vstride = 1 + tex_mtx + pos_w + nrm_w;
            if n.checked_mul(vstride)
                .is_none_or(|need| need > end - at - 3)
            {
                return Err(MiiError::Format);
            }
            dl[at - prim] = kind | 1; // GX_VTXFMT1
            at += 3;
            let first = body.nverts;

            for _ in 0..n {
                let mtx = usize::from(b.rd8(at));
                at += 1 + tex_mtx;
                let p = if pos_w == 1 {
                    usize::from(b.rd8(at))
                } else {
                    usize::from(b.rd16(at))
                };
                at += pos_w;
                let q = if nrm_w == 1 {
                    usize::from(b.rd8(at))
                } else {
                    usize::from(b.rd16(at))
                };
                at += nrm_w;

                let bone = if mtx / 3 < 16 { slot_bone[mtx / 3] } else { -1 };
                if b.bad || p >= npos || q >= nnrm || bone < 0 || body.nverts >= vcap {
                    return Err(MiiError::Format);
                }
                body.vbone.push(bone as u8);
                body.vpos.extend_from_slice(&pos[3 * p..3 * p + 3]);
                body.vnrm.extend_from_slice(&nrm[3 * q..3 * q + 3]);
                body.nverts += 1;
            }

            for v in 0..n.saturating_sub(2) {
                let (a, c, d) = if kind == 0x90 {
                    if v % 3 != 0 {
                        continue;
                    }
                    (v, v + 1, v + 2)
                } else if kind == 0x98 {
                    if v % 2 != 0 {
                        (v + 1, v, v + 2)
                    } else {
                        (v, v + 1, v + 2)
                    }
                } else {
                    (0, v + 1, v + 2)
                };
                body.tris[mesh].push((first + a) as u16);
                body.tris[mesh].push((first + c) as u16);
                body.tris[mesh].push((first + d) as u16);
                body.ntris[mesh] += 1;
            }
            verts += n;
            continue;
        }
        return Err(MiiError::Format);
    }

    #[cfg(target_arch = "powerpc")]
    dl.dc_flush();

    let oi = body.nobjs;
    body.obj[oi] = MiiBodyObj {
        dl: Some(dl),
        dl_size,
        vcd: lo,
        mesh,
        pos: pv,
        nrm: pn,
    };
    body.nobjs += 1;

    if b.bad || verts == 0 {
        return Err(MiiError::Format);
    }
    Ok(())
}

fn read_materials<'a>(
    b: &mut Buf<'a>,
    grp: usize,
    body: &mut MiiBody,
    env: &mut Option<&'a str>,
    shadow: &mut Option<&'a str>,
) {
    let Some(n) = b.group_count(grp) else { return };
    for i in 0..n.min(16) {
        let (_, e) = b.group_entry(grp, i);
        if b.rd32(e + 0x2C) == 0 {
            continue;
        }
        let xlu = (b.rd32(e + 0x10) >> 31) != 0;
        let ref_off = e.wrapping_add(b.rd32(e + 0x30) as usize);
        let name_off = b.rd32(ref_off) as usize;
        let tex_name = b.rdname(ref_off.wrapping_add(name_off));
        if b.bad {
            return;
        }
        if !xlu {
            if env.is_none() {
                *env = Some(tex_name);
            }
            continue;
        }
        if shadow.is_some() {
            continue;
        }
        *shadow = Some(tex_name);
        body.shadow_rgb = [32, 32, 32];
        let dl = e.wrapping_add(b.rd32(e + 0x38) as usize);
        let mut k = 0usize;
        while k + 5 <= 0x180 && b.check(dl + k, 5) {
            let v = (u32::from(b.rd8(dl + k + 2)) << 16)
                | (u32::from(b.rd8(dl + k + 3)) << 8)
                | u32::from(b.rd8(dl + k + 4));
            if b.rd8(dl + k) != 0x61 || ((v >> 23) & 1) != 0 {
                k += 1;
                continue;
            }
            let reg = b.rd8(dl + k + 1);
            if reg == 0xE2 {
                body.shadow_rgb[0] = (v & 0x7FF).min(255) as u8;
                k += 5;
            } else if reg == 0xE3 {
                body.shadow_rgb[2] = (v & 0x7FF).min(255) as u8;
                body.shadow_rgb[1] = ((v >> 12) & 0x7FF).min(255) as u8;
                k += 5;
            } else {
                k += 1;
            }
        }
    }
}

fn read_model<'a>(
    b: &mut Buf<'a>,
    m: usize,
    body: &mut MiiBody,
    env: &mut Option<&'a str>,
    shadow: &mut Option<&'a str>,
) -> MiiResult<()> {
    let ver = b.rd32(m + 8);
    let (bi, vi, ni, oi, count) = sections(ver).ok_or(MiiError::Format)?;
    let mut sec = [0u32; 14];
    for (i, slot) in sec[..count].iter_mut().enumerate() {
        *slot = b.rd32(m + 0x10 + 4 * i);
    }
    if b.bad || sec[bi] == 0 || sec[vi] == 0 || sec[ni] == 0 || sec[oi] == 0 {
        return Err(MiiError::Format);
    }
    read_bones(b, m + sec[bi] as usize, body)?;
    let mat_idx = if count == 11 { 6 } else { 8 };
    if sec[mat_idx] != 0 {
        read_materials(b, m + sec[mat_idx] as usize, body, env, shadow);
        b.bad = false;
    }

    body.matrix_bone = [-1; MII_BODY_MATRICES];
    for i in 0..body.nbones {
        let mid = body.bone[i].matrix;
        if mid >= 0 && (mid as usize) < MII_BODY_MATRICES {
            body.matrix_bone[mid as usize] = i as i8;
        }
    }

    let vg = m + sec[vi] as usize;
    let ng = m + sec[ni] as usize;
    let og = m + sec[oi] as usize;
    let nv = b.group_count(vg).ok_or(MiiError::Format)?;
    let no = b.group_count(ng).ok_or(MiiError::Format)?;
    let obj_count = b.group_count(og).ok_or(MiiError::Format)?;
    if nv == 0 || nv > 8 || no == 0 || no > 8 || obj_count == 0 {
        return Err(MiiError::Format);
    }

    let mut pos: [Vec<f32>; 8] = Default::default();
    let mut nrm: [Vec<f32>; 8] = Default::default();
    let mut vname: [&str; 8] = [""; 8];

    for i in 0..nv {
        let (name, e) = b.group_entry(vg, i);
        vname[i] = name;
        let (arr, meta) = array3(b, e, false)?;
        pos[i] = arr;
        body.pos_array[i] = meta;
    }
    for (i, slot) in nrm.iter_mut().enumerate().take(no) {
        let (_, e) = b.group_entry(ng, i);
        let (arr, meta) = array3(b, e, true)?;
        *slot = arr;
        body.nrm_array[i] = meta;
    }

    let mut cap = 0u32;
    for i in 0..obj_count {
        if cap > 0x10000 {
            break;
        }
        let (_, o) = b.group_entry(og, i);
        let verts = b.rd32(o + 0x28);
        cap = cap.saturating_add(if verts > 0x30000 {
            0x10001
        } else {
            verts / 3 + 1
        });
    }
    if b.bad || cap > 0x10000 {
        return Err(MiiError::Format);
    }
    let vcap = cap as usize;
    body.vbone
        .try_reserve_exact(vcap)
        .map_err(|_| MiiError::Mem)?;
    body.vpos
        .try_reserve_exact(3 * vcap)
        .map_err(|_| MiiError::Mem)?;
    body.vnrm
        .try_reserve_exact(3 * vcap)
        .map_err(|_| MiiError::Mem)?;

    for i in 0..obj_count {
        let (_, o) = b.group_entry(og, i);
        let node = b.rd32(o + 8) as i32;
        let pv = b.rd16(o + 0x48) as i16 as isize;
        if node >= 0 {
            let nu = node as usize;
            if nu < MII_BODY_MATRICES
                && body.matrix_bone[nu] >= 0
                && pv >= 0
                && (pv as usize) < nv
                && body.shadow < 0
            {
                body.shadow = i32::from(body.matrix_bone[nu]);
                for x in pos[pv as usize].as_chunks::<3>().0 {
                    body.shadow_half = body.shadow_half.max(libm::fabsf(x[0]));
                }
            }
            continue;
        }
        let pn = b.rd16(o + 0x4A) as i16 as isize;
        if pv < 0 || (pv as usize) >= nv || pn < 0 || (pn as usize) >= no {
            return Err(MiiError::Format);
        }
        let pvu = pv as usize;
        let pnu = pn as usize;
        let mesh = usize::from(vname[pvu].contains("pants"));
        read_object(
            b,
            o,
            body,
            ObjectGeometry {
                pos: &pos[pvu],
                nrm: &nrm[pnu],
                mesh,
                pv: pvu,
                pn: pnu,
                vcap,
            },
        )?;
    }

    if body.ntris[0] == 0 || body.ntris[1] == 0 {
        return Err(MiiError::Format);
    }

    for m_idx in 0..2 {
        for tri in body.tris[m_idx].as_chunks::<3>().0 {
            if !same_spot(body, tri[0], tri[1])
                && !same_spot(body, tri[1], tri[2])
                && !same_spot(body, tri[0], tri[2])
            {
                body.full_tris += 1;
            }
        }
    }
    Ok(())
}

#[inline]
fn key_f(p: &[u8]) -> f32 {
    f32::from_bits(u32::from_be_bytes([p[0], p[1], p[2], p[3]]))
}

fn read_anim(b: &mut Buf<'_>, c: usize, body: &MiiBody, name: &str) -> MiiResult<MiiAnim> {
    let grp = c.wrapping_add(b.rd32(c + 0x10) as usize);
    if b.rd32(c + 8) != 3 {
        return Err(MiiError::Format);
    }
    let frames = i32::from(b.rd16(c + 0x1C));
    let loop_flag = b.rd32(c + 0x20) != 0;
    let n = b.group_count(grp).ok_or(MiiError::Format)?;
    if frames <= 0 {
        return Err(MiiError::Format);
    }

    let (nbuf, nlen) = copy_name::<24>(name);
    let mut anim = MiiAnim {
        name: nbuf,
        name_len: nlen,
        frames,
        loop_flag,
        ..MiiAnim::default()
    };

    for i in 0..n {
        let (bname, e) = b.group_entry(grp, i);
        let Some(bone) = bone_named(&body.bone[..body.nbones], bname) else {
            continue;
        };
        let code = b.rd32(e + 4);
        anim.has[bone] = true;
        anim.track[bone].code = code;
        let mut p = e + 8;
        for comp in 0..3usize {
            if ((code >> (22 + comp)) & 1) == 0 {
                continue;
            }
            let axes = if comp == 0 && ((code >> 4) & 1) != 0 {
                1
            } else {
                3
            };
            for ax in 0..axes {
                let slot = 3 * comp + ax;
                if ((code >> (13 + slot)) & 1) != 0 {
                    let val = b.rdf(p);
                    if !sane(val) {
                        return Err(MiiError::Format);
                    }
                    anim.track[bone].c[slot] = val;
                } else {
                    let k = e.wrapping_add(b.rd32(p) as usize);
                    let keys = usize::from(b.rd16(k));
                    let fmt = if comp == 1 {
                        ((code >> 25) & 3) as usize
                    } else {
                        3
                    };
                    if comp == 1 && fmt == 0 {
                        return Err(MiiError::Format);
                    }
                    let stride = match fmt {
                        1 => 4,
                        2 => 6,
                        _ => 12,
                    };
                    if keys == 0 || keys > (frames as usize) + 1 || !b.check(k + 8, keys * stride) {
                        return Err(MiiError::Format);
                    }
                    if fmt == 3 {
                        for j in 0..3 * keys {
                            if !sane(key_f(&b.d[k + 8 + 4 * j..])) {
                                return Err(MiiError::Format);
                            }
                        }
                    }
                    anim.track[bone].keys[slot] = Some(k);
                }
                p += 4;
            }
            if axes == 1 {
                anim.track[bone].c[1] = anim.track[bone].c[0];
                anim.track[bone].c[2] = anim.track[bone].c[0];
                anim.track[bone].keys[1] = anim.track[bone].keys[0];
                anim.track[bone].keys[2] = anim.track[bone].keys[0];
            }
        }
    }

    if b.bad {
        Err(MiiError::Format)
    } else {
        Ok(anim)
    }
}

fn keys_at(k: &[u8], fmt: u32, angle: bool, f: f32) -> f32 {
    let n = usize::from(u16::from_be_bytes([k[0], k[1]]));
    let mut f0 = 0.0f32;
    let mut v0 = 0.0f32;
    let mut t0 = 0.0f32;

    for i in 0..n {
        let (fi, mut vi, ti) = if fmt == 1 {
            let e = &k[8 + 4 * i..];
            let slope = (i32::from(e[2] & 0xF) << 8) | i32::from(e[3]);
            let fi = f32::from(e[0]);
            let vi = f32::from((u16::from(e[1]) << 4) | u16::from(e[2] >> 4)) * 360.0 / 4096.0;
            let ti = (if slope >= 0x800 {
                slope - 0x1000
            } else {
                slope
            }) as f32
                / 32.0;
            (fi, vi, ti)
        } else if fmt == 2 {
            let e = &k[8 + 6 * i..];
            let fi = f32::from(u16::from_be_bytes([e[0], e[1]])) / 32.0;
            let vi = f32::from(i16::from_be_bytes([e[2], e[3]])) * 360.0 / 65536.0;
            let ti = f32::from(i16::from_be_bytes([e[4], e[5]])) * 360.0 / 65536.0;
            (fi, vi, ti)
        } else {
            let e = &k[8 + 12 * i..];
            (key_f(e), key_f(&e[4..]), key_f(&e[8..]))
        };

        if i == 0 && f <= fi {
            return vi;
        }
        if angle && i > 0 {
            vi = v0 + libm::remainderf(vi - v0, 360.0);
        }
        if i > 0 && f <= fi {
            let dt = fi - f0;
            let s = if dt > 0.0 { (f - f0) / dt } else { 0.0 };
            let s2 = s * s;
            let s3 = s2 * s;
            return v0 * (2.0 * s3 - 3.0 * s2 + 1.0)
                + vi * (-2.0 * s3 + 3.0 * s2)
                + (s3 - 2.0 * s2 + s) * t0 * dt
                + (s3 - s2) * ti * dt;
        }
        f0 = fi;
        v0 = vi;
        t0 = ti;
    }
    v0
}

fn track_at(data: &[u8], a: &MiiAnim, bone: usize, slot: usize, f: f32) -> f32 {
    let Some(k_off) = a.track[bone].keys[slot] else {
        return a.track[bone].c[slot];
    };
    let is_rot = (3..6).contains(&slot);
    let fmt = if is_rot {
        (a.track[bone].code >> 25) & 3
    } else {
        3
    };
    keys_at(&data[k_off..], fmt, is_rot, f)
}

fn read_tex(b: &mut Buf<'_>, t: usize, tex: &mut MiiBodyTex) {
    let w = usize::from(b.rd16(t + 0x1C));
    let h = usize::from(b.rd16(t + 0x1E));
    let data = t.wrapping_add(b.rd32(t + 0x10) as usize);
    if b.bad
        || !b.check(t, 0x24)
        || &b.d[t..t + 4] != b"TEX0"
        || b.rd32(t + 0x20) != 1
        || w == 0
        || h == 0
        || w > 1024
        || h > 1024
        || w % 8 != 0
        || h % 4 != 0
        || !b.check(data, w * h)
        || tex.is_present()
    {
        return;
    }
    if let Ok(buf) = AlignedBuf::copy_padded(&b.d[data..data + w * h]) {
        tex.gx = Some(buf);
        tex.w = w as u16;
        tex.h = h as u16;
    }
}

impl MiiBody {
    /// Parses and validates a `BRRES` body archive by taking ownership of `data`.
    pub fn attach_owned(data: Vec<u8>) -> MiiResult<Self> {
        let size = data.len();
        if !(0x20..=MII_RES_MAX_SIZE).contains(&size) || &data[..4] != b"bres" {
            return Err(MiiError::Format);
        }

        let mut body = Self {
            data: Vec::new(),
            nbones: 0,
            bone: [MiiBone::default(); MII_BODY_BONES],
            head: 0,
            chest: None,
            nverts: 0,
            vbone: Vec::new(),
            vpos: Vec::new(),
            vnrm: Vec::new(),
            ntris: [0, 0],
            tris: [Vec::new(), Vec::new()],
            nanims: 0,
            anim: Vec::new(),
            nobjs: 0,
            obj: core::array::from_fn(|_| MiiBodyObj::default()),
            pos_array: core::array::from_fn(|_| MiiBodyArray::default()),
            nrm_array: core::array::from_fn(|_| MiiBodyArray::default()),
            nmatrices: 0,
            matrix_bone: [-1; MII_BODY_MATRICES],
            wait_anim: -1,
            env: MiiBodyTex::default(),
            shadow_tex: MiiBodyTex::default(),
            shadow: -1,
            shadow_half: 0.0,
            shadow_rgb: [0; 3],
            full_tris: 0,
            nlods: 0,
            lod: core::array::from_fn(|_| MiiBodyLod::default()),
            memo: SpinLock::new(PoseMemoCache::default()),
        };

        let mut env: Option<&str> = None;
        let mut shadow: Option<&str> = None;
        let mut model_found = false;
        let mut anims = Vec::new();

        {
            let mut b = Buf::new(&data);
            let root = usize::from(b.rd16(0x0C));
            let nf = b.group_count(root + 8).ok_or(MiiError::Format)?;

            for i in 0..nf {
                let (folder, fat) = b.group_entry(root + 8, i);
                if model_found || folder != "3DModels(NW4R)" {
                    continue;
                }
                if let Some(n) = b.group_count(fat)
                    && n > 0
                {
                    let (_, m) = b.group_entry(fat, 0);
                    if b.check(m, 0x40) && &data[m..m + 4] == b"MDL0" {
                        read_model(&mut b, m, &mut body, &mut env, &mut shadow)?;
                        model_found = true;
                    }
                }
            }
            if !model_found {
                return Err(MiiError::Format);
            }

            for i in 0..nf {
                let (folder, fat) = b.group_entry(root + 8, i);
                if folder != "AnmChr(NW4R)" {
                    continue;
                }
                let Some(n) = b.group_count(fat) else {
                    continue;
                };
                for j in 0..n {
                    if anims.len() >= MII_BODY_ANIMS {
                        break;
                    }
                    let (name, c) = b.group_entry(fat, j);
                    b.bad = false;
                    if !b.check(c, 0x28) || &data[c..c + 4] != b"CHR0" {
                        continue;
                    }
                    if let Ok(a) = read_anim(&mut b, c, &body, name) {
                        anims.push(a);
                    }
                }
            }

            for i in 0..nf {
                let (folder, fat) = b.group_entry(root + 8, i);
                if folder != "Textures(NW4R)" {
                    continue;
                }
                let Some(n) = b.group_count(fat) else {
                    continue;
                };
                for j in 0..n {
                    let (name, t) = b.group_entry(fat, j);
                    b.bad = false;
                    if env == Some(name) {
                        read_tex(&mut b, t, &mut body.env);
                    }
                    if shadow == Some(name) {
                        read_tex(&mut b, t, &mut body.shadow_tex);
                    }
                }
            }
        }

        if !body.shadow_tex.is_present() || body.shadow_half <= 0.0 {
            body.shadow = -1;
        }
        body.nanims = anims.len();
        body.anim = anims;
        body.data = data;
        body.wait_anim = mii_body_anim(&body, "bodyWait");
        Ok(body)
    }

    /// Parses and validates a copy of `data` as an `MiiBody`.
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

    /// Loads `maleBody.brres` (`None`) or a specified path from Wii SD storage.
    #[cfg(target_arch = "powerpc")]
    pub fn load(path: Option<&str>) -> MiiResult<Self> {
        let bytes = read_sd_file(path.unwrap_or(MII_BODY_MALE_PATH), MII_RES_MAX_SIZE)?;
        Self::attach_owned(bytes)
    }

    /// Returns the index of animation `name`, or `-1` if not found.
    pub fn anim(&self, name: &str) -> i32 {
        mii_body_anim(self, name)
    }

    /// Returns all parsed animation clips.
    pub fn anims(&self) -> &[MiiAnim] {
        &self.anim
    }

    /// Returns `(name, frames, loops)` for animation `index`, if present.
    pub fn anim_info(&self, index: usize) -> Option<(&str, i32, bool)> {
        let a = self.anim.get(index)?;
        Some((a.name_str(), a.frames, a.loop_flag))
    }

    /// Returns the skeleton bones.
    pub fn bones(&self) -> &[MiiBone] {
        &self.bone[..self.nbones]
    }

    /// Returns the `head` bone index.
    pub fn head_bone(&self) -> usize {
        self.head
    }

    /// Returns the `chest` bone index, if present.
    pub fn chest_bone(&self) -> Option<usize> {
        self.chest
    }

    /// Returns a reference to the `env0` I8 shading texture.
    pub fn env_tex(&self) -> &MiiBodyTex {
        &self.env
    }

    /// Returns a reference to the floor `shadow` I8 texture.
    pub fn shadow_tex(&self) -> &MiiBodyTex {
        &self.shadow_tex
    }

    /// Samples `(scale, rotation_deg, translation)` of `bone_idx` at `frame` of `anim_idx`.
    pub fn sample_bone_local(
        &self,
        anim_idx: usize,
        bone_idx: usize,
        frame: f32,
    ) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let mut r = [0.0; 3];
        let mut t = [0.0; 3];
        let mut s = [0.0; 3];
        let a = self.anim.get(anim_idx);
        if bone_idx < self.nbones {
            bone_local(self, a, frame, bone_idx, &mut r, &mut t, &mut s);
        }
        (s, r, t)
    }

    /// Returns `(memo_hits, memo_misses)` from the 16-entry pose cache.
    pub fn memo_stats(&self) -> (u32, u32) {
        let m = self.memo.lock();
        (m.hits, m.misses)
    }

    /// Builds up to `MII_BODY_LODS` coarser display lists by quadric edge collapse.
    pub fn make_lods(&mut self, tolerances: Option<&[f32]>) -> MiiResult<()> {
        mii_body_make_lods(self, tolerances)
    }

    /// Selects the body LOD level (`0..=nlods`) for a Mii `pixels_tall` on screen.
    pub fn lod_for(&self, pixels_tall: f32) -> i32 {
        mii_body_lod_for(self, pixels_tall)
    }
}

/// Parses and validates a copy of `data` as an `MiiBody`.
pub fn mii_body_attach(data: &[u8]) -> MiiResult<MiiBody> {
    MiiBody::attach(data)
}

/// Loads `maleBody.brres` (`None`) or `path` from Wii SD storage.
#[cfg(target_arch = "powerpc")]
pub fn mii_body_load(path: Option<&str>) -> MiiResult<MiiBody> {
    MiiBody::load(path)
}

/// Returns the index of the animation named `name`, or `-1`.
pub fn mii_body_anim(body: &MiiBody, name: &str) -> i32 {
    for (i, a) in body.anim.iter().enumerate() {
        if a.name_str() == name {
            return i as i32;
        }
    }
    -1
}

fn pick_anim(body: &MiiBody, anim1: i32, frame: f32) -> (i32, Option<&MiiAnim>, f32) {
    let mut anim = anim1 - 1;
    let mut f = 0.0f32;
    if anim < 0 || (anim as usize) >= body.nanims {
        anim = body.wait_anim;
    }
    let a = if anim >= 0 {
        body.anim.get(anim as usize)
    } else {
        None
    };
    if let Some(an) = a
        && anim1 > 0
        && (anim1 as usize) <= body.nanims
    {
        let frames = an.frames as f32;
        f = libm::fmodf(frame, frames);
        if f < 0.0 {
            f += frames;
        }
    }
    (anim, a, f)
}

fn bone_local(
    body: &MiiBody,
    a: Option<&MiiAnim>,
    f: f32,
    i: usize,
    r: &mut [f32; 3],
    t: &mut [f32; 3],
    s: &mut [f32; 3],
) {
    let bn = &body.bone[i];
    let name = bn.name_str();
    let animated = a.is_some_and(|an| an.has[i])
        && bn.parent >= 0
        && name != "aslope_root"
        && name != "position_root";
    *r = bn.r;
    *t = bn.t;
    *s = bn.s;

    if let (true, Some(an)) = (animated, a) {
        let code = an.track[i].code;
        if ((code >> 22) & 1) != 0 {
            for (k, sk) in s.iter_mut().enumerate() {
                *sk = track_at(&body.data, an, i, k, f);
            }
        }
        if (code & 2) != 0 {
            *r = [0.0; 3];
            *t = [0.0; 3];
        } else {
            if ((code >> 23) & 1) != 0 {
                for (k, rk) in r.iter_mut().enumerate() {
                    *rk = track_at(&body.data, an, i, 3 + k, f);
                }
            } else if (code & 0x20) != 0 {
                *r = [0.0; 3];
            }
            if ((code >> 24) & 1) != 0 {
                for (k, tk) in t.iter_mut().enumerate() {
                    *tk = track_at(&body.data, an, i, 6 + k, f);
                }
            } else if (code & 0x40) != 0 {
                *t = [0.0; 3];
            }
        }
    }
}

fn m33_quat(m: &M33) -> [f32; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    if tr > 0.0 {
        let s = libm::sqrtf(tr + 1.0) * 2.0;
        [
            s / 4.0,
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = libm::sqrtf(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2.0;
        [
            (m[2][1] - m[1][2]) / s,
            s / 4.0,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = libm::sqrtf(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2.0;
        [
            (m[0][2] - m[2][0]) / s,
            (m[0][1] + m[1][0]) / s,
            s / 4.0,
            (m[1][2] + m[2][1]) / s,
        ]
    } else {
        let s = libm::sqrtf(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2.0;
        [
            (m[1][0] - m[0][1]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            s / 4.0,
        ]
    }
}

fn quat_m33(q: [f32; 4]) -> M33 {
    let (w, x, y, z) = (q[0], q[1], q[2], q[3]);
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn blend_rot(a: &M33, b: &M33, w: f32) -> M33 {
    let qa = m33_quat(a);
    let qb = m33_quat(b);
    let d: f32 = (0..4).map(|k| qa[k] * qb[k]).sum();
    let mut q = [0.0f32; 4];
    let mut l = 0.0f32;
    for k in 0..4 {
        let bk = if d < 0.0 { -qb[k] } else { qb[k] };
        q[k] = qa[k] * (1.0 - w) + bk * w;
        l += q[k] * q[k];
    }
    let inv = if l > 0.0 { 1.0 / libm::sqrtf(l) } else { 1.0 };
    for qk in &mut q {
        *qk *= inv;
    }
    quat_m33(q)
}

/// Returns `(frame, done)` for animation `anim` (`1 + index`) at `seconds`.
pub fn mii_anim_frame(body: &MiiBody, anim: i32, seconds: f32) -> (f32, bool) {
    let a = if anim > 0 && (anim as usize) <= body.nanims {
        Some(&body.anim[(anim - 1) as usize])
    } else {
        None
    };
    let f = if seconds > 0.0 { seconds * 60.0 } else { 0.0 };
    let Some(an) = a else {
        return (f, false);
    };
    if an.loop_flag {
        return (f, false);
    }
    let end = (an.frames as f32) - 0.01;
    if f >= end { (end, true) } else { (f, false) }
}

/// Returns eased smoothstep cross-fade weight (`1.0` at `seconds <= 0`, `0.0` at `seconds >= length`).
pub fn mii_fade_weight(seconds: f32, length: f32) -> f32 {
    if length.is_nan() || length <= 0.0 || seconds.is_nan() || seconds >= length {
        return 0.0;
    }
    let x = if seconds > 0.0 {
        1.0 - seconds / length
    } else {
        1.0
    };
    x * x * (3.0 - 2.0 * x)
}

const FACE_CUES: [(&str, f32, f32, usize); 16] = [
    ("bodyCatnap_00", 0.0, 1.0, MII_EXPR_BLINK),
    ("bodyCatnap_01", 0.0, 0.5, MII_EXPR_BLINK),
    ("bodyCatnap_01", 0.5, 0.7, MII_EXPR_SURPRISE),
    ("bodyGreeting", 0.0, 1.0, MII_EXPR_SMILE),
    ("bodySlap_00", 0.45, 1.0, MII_EXPR_ANGER),
    ("bodySlap_01", 0.45, 1.0, MII_EXPR_SMILE),
    ("bodySlap_02", 0.45, 1.0, MII_EXPR_SMILE),
    ("bodySlap_03", 0.45, 1.0, MII_EXPR_ANGER),
    ("bodySlap_04", 0.45, 1.0, MII_EXPR_SMILE),
    ("bodySlap_05", 0.45, 1.0, MII_EXPR_SORROW),
    ("bodySlap_", 0.0, 0.45, MII_EXPR_SURPRISE),
    ("bodySlip_", 0.0, 0.55, MII_EXPR_SURPRISE),
    ("bodySlip_", 0.55, 1.0, MII_EXPR_SORROW),
    ("bodysnart_", 0.2, 0.45, MII_EXPR_OPEN_MOUTH),
    ("bodysnart_", 0.45, 0.65, MII_EXPR_BLINK),
    ("bodyWallow", 0.0, 1.0, MII_EXPR_SURPRISE),
];

/// Returns the authored expression cue for `anim` (`1 + index`) at `frame`, or `other`.
pub fn mii_anim_expression(body: &MiiBody, anim: i32, frame: f32, other: i32) -> i32 {
    if anim < 1 || (anim as usize) > body.nanims {
        return other;
    }
    let a = &body.anim[(anim - 1) as usize];
    let name = a.name_str();
    if name.starts_with("bodyTalk") {
        return if ((frame / 7.0) as i32) % 2 != 0 {
            MII_EXPR_OPEN_MOUTH as i32
        } else {
            other
        };
    }
    let frames = a.frames as f32;
    let mut x = libm::fmodf(frame, frames) / frames;
    if x < 0.0 {
        x += 1.0;
    }
    for &(prefix, from, to, expr) in &FACE_CUES {
        if name.starts_with(prefix) && x >= from && x < to {
            return expr as i32;
        }
    }
    other
}

fn eval_pose_locals(body: &MiiBody, pose: Option<&MiiPose>) -> PoseMemoEntry {
    let (a_idx, a, f) = pick_anim(
        body,
        pose.map_or(0, |p| p.anim),
        pose.map_or(0.0, |p| p.frame),
    );
    let mut w = 0.0f32;
    let mut a2_idx = -1i32;
    let mut a2 = None;
    let mut f2 = 0.0f32;
    if let Some(p) = pose
        && p.from_weight > 0.0
    {
        w = if p.from_weight < 1.0 {
            p.from_weight
        } else {
            1.0
        };
        let (idx2, anim2, fr2) = pick_anim(body, p.from_anim, p.from_frame);
        a2_idx = idx2;
        a2 = anim2;
        f2 = fr2;
    }

    if pose.is_some() {
        let mut memo = body.memo.lock();
        if memo.entries.is_empty() {
            memo.entries = vec![PoseMemoEntry::default(); MII_POSE_MEMO];
        }
        let mut found = None;
        for m in &memo.entries {
            if m.a == a_idx && m.f == f && m.w == w && (w == 0.0 || (m.a2 == a2_idx && m.f2 == f2))
            {
                found = Some(*m);
                break;
            }
        }
        if let Some(m) = found {
            memo.hits += 1;
            return m;
        }
        memo.misses += 1;
    }

    let mut entry = PoseMemoEntry {
        a: a_idx,
        a2: a2_idx,
        f,
        f2,
        w,
        ..PoseMemoEntry::default()
    };

    for i in 0..body.nbones {
        let mut r = [0.0; 3];
        bone_local(body, a, f, i, &mut r, &mut entry.t[i], &mut entry.s[i]);
        entry.r[i] = rot_xyz(r);
        if w > 0.0 {
            let mut r2 = [0.0; 3];
            let mut t2 = [0.0; 3];
            let mut s2 = [0.0; 3];
            bone_local(body, a2, f2, i, &mut r2, &mut t2, &mut s2);
            let from = rot_xyz(r2);
            entry.r[i] = blend_rot(&entry.r[i], &from, w);
            for k in 0..3 {
                entry.t[i][k] += (t2[k] - entry.t[i][k]) * w;
                entry.s[i][k] += (s2[k] - entry.s[i][k]) * w;
            }
        }
    }

    if pose.is_some() {
        let mut memo = body.memo.lock();
        let next = memo.next;
        memo.entries[next] = entry;
        memo.next = (next + 1) % MII_POSE_MEMO;
    }

    entry
}

/// Computes world-space rotation and position for every bone in `model`'s Wii body.
pub fn mii_body_pose(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    rot: &mut [M33],
    pos: &mut [[f32; 3]],
) {
    let Some(body) = model.body.as_deref() else {
        return;
    };
    if rot.len() < body.nbones || pos.len() < body.nbones {
        return;
    }
    if pose.is_some_and(|p| p.reuse) {
        let sc = model.scratch.lock();
        if sc.posed {
            for i in 0..body.nbones {
                for k in 0..3 {
                    rot[i][k] = [sc.last_w[i][k][0], sc.last_w[i][k][1], sc.last_w[i][k][2]];
                    pos[i][k] = sc.last_w[i][k][3];
                }
            }
            return;
        }
    }

    let lp = eval_pose_locals(body, pose);
    for i in 0..body.nbones {
        let bn = &body.bone[i];
        let t = lp.t[i];
        if bn.parent < 0 {
            rot[i] = lp.r[i];
            pos[i] = t;
        } else {
            let p = bn.parent as usize;
            let ps = model.bone_scale[p];
            let st = [t[0] * ps[0], t[1] * ps[1], t[2] * ps[2]];
            rot[i] = mul33(&rot[p], &lp.r[i]);
            for k in 0..3 {
                pos[i][k] =
                    pos[p][k] + rot[p][k][0] * st[0] + rot[p][k][1] * st[1] + rot[p][k][2] * st[2];
            }
        }
    }
    for p in &mut pos[..body.nbones] {
        p[1] += model.ground;
    }
}

/// Computes the floor shadow matrix (`3x4` taking `[-1..1]^2` at `Y=0` into body space).
pub fn mii_body_shadow(model: &MiiModel, pose: Option<&MiiPose>) -> Option<[[f32; 4]; 3]> {
    let body = model.body.as_deref()?;
    if body.shadow < 0 || (body.shadow as usize) >= body.nbones {
        return None;
    }
    let sb = body.shadow as usize;
    let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
    mii_body_pose(model, pose, &mut rot, &mut pos);
    let lp = eval_pose_locals(body, pose);
    let sc = lp.s[sb];
    if libm::fabsf(sc[0]) < 0.02 && libm::fabsf(sc[2]) < 0.02 {
        return None;
    }
    let chest_or_head = body.chest.unwrap_or(body.head);
    let w = body.shadow_half * model.bone_scale[chest_or_head][1];
    let mut m = [[0.0f32; 4]; 3];
    for r in 0..3 {
        for j in 0..3 {
            m[r][j] = rot[sb][r][j] * sc[j] * w;
        }
        m[r][3] = pos[sb][r];
    }
    m[1][3] -= model.ground;
    if let Some(p) = pose
        && p.shadow_drop > 0.0
    {
        let k = 1.0 / (1.0 + p.shadow_drop / 120.0);
        for row in &mut m {
            for cell in &mut row[..3] {
                *cell *= k;
            }
        }
        m[1][3] -= p.shadow_drop;
    }
    m[1][3] += 0.1;
    Some(m)
}

/// Computes an effect attachment matrix in the Mii's own space (`head = true` or floor).
pub fn mii_fx_place(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    head: bool,
) -> MiiResult<[[f32; 4]; 3]> {
    const BIND_HEAD: M33 = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let body = model.body.as_deref();
    let head_only = pose.is_some_and(|p| p.head_only);
    let wb = body.is_some() && !head_only;

    let mut f = if head {
        BIND_HEAD
    } else {
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    };
    let mut o = [0.0f32; 3];
    let mut k = 1.0f32;

    if let (true, Some(b)) = (wb, body) {
        let chest_or_head = b.chest.unwrap_or(b.head);
        k = model.bone_scale[chest_or_head][0];
        let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
        let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
        mii_body_pose(model, pose, &mut rot, &mut pos);
        if head {
            f = rot[b.head];
            o = pos[b.head];
        } else {
            let mut lo = 0usize;
            for i in 1..b.nbones {
                if b.bone[i].parent >= 0
                    && i as i32 != b.shadow
                    && (lo == 0 || pos[i][1] < pos[lo][1])
                {
                    lo = i;
                }
            }
            o[0] = pos[lo][0];
            o[2] = pos[lo][2];
        }
    } else if head && !head_only {
        o[1] = model.head_y;
    }

    if !head_only {
        o[1] += pose.map_or(0.0, |p| p.bob);
    }

    let yaw = pose.map_or(0.0, |p| p.yaw);
    let cy = libm::cosf(yaw);
    let sy = libm::sinf(yaw);
    let mut at = [[0.0f32; 4]; 3];
    for j in 0..3 {
        at[0][j] = (cy * f[0][j] + sy * f[2][j]) * k;
        at[1][j] = f[1][j] * k;
        at[2][j] = (-sy * f[0][j] + cy * f[2][j]) * k;
    }
    at[0][3] = cy * o[0] + sy * o[2];
    at[1][3] = o[1];
    at[2][3] = -sy * o[0] + cy * o[2];
    Ok(at)
}

/// Computes an effect attachment matrix in world space (`place * mii_fx_place(...)`).
pub fn mii_fx_place_in(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    head: bool,
    place: Option<&[[f32; 4]; 3]>,
) -> MiiResult<[[f32; 4]; 3]> {
    let own = mii_fx_place(model, pose, head)?;
    let Some(pl) = place else {
        return Ok(own);
    };
    let mut at = [[0.0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..4 {
            at[i][j] = pl[i][0] * own[0][j]
                + pl[i][1] * own[1][j]
                + pl[i][2] * own[2][j]
                + if j == 3 { pl[i][3] } else { 0.0 };
        }
    }
    Ok(at)
}

/// Computes unscaled world matrices for every bone on PowerPC (used by `draw.rs`).
#[cfg(target_arch = "powerpc")]
pub fn mii_body_world(model: &MiiModel, pose: Option<&MiiPose>, world: &mut [ogc_gu::Mtx]) {
    let Some(body) = model.body.as_deref() else {
        return;
    };
    if world.len() < body.nbones {
        return;
    }
    let lp = eval_pose_locals(body, pose);
    for i in 0..body.nbones {
        let bn = &body.bone[i];
        let t = lp.t[i];
        let mut local: ogc_gu::Mtx = [[0.0; 4]; 3];
        for r in 0..3 {
            local[r][0] = lp.r[i][r][0];
            local[r][1] = lp.r[i][r][1];
            local[r][2] = lp.r[i][r][2];
        }
        if bn.parent < 0 {
            local[0][3] = t[0];
            local[1][3] = t[1] + model.ground;
            local[2][3] = t[2];
            world[i] = local;
        } else {
            let p = bn.parent as usize;
            let ps = model.bone_scale[p];
            local[0][3] = t[0] * ps[0];
            local[1][3] = t[1] * ps[1];
            local[2][3] = t[2] * ps[2];
            let parent_mtx = world[p];
            // SAFETY: `parent_mtx`, `local`, and `world[i]` are valid `Mtx` pointers.
            unsafe {
                ogc_gu::mtx_concat(&parent_mtx, &local, &mut world[i]);
            }
        }
    }
}

/// Skins all body vertices on the CPU into `model.skin_pos` and `model.skin_nrm`.
pub fn mii_body_skin(model: &mut MiiModel, pose: Option<&MiiPose>) {
    let Some(body) = model.body.clone() else {
        return;
    };
    if model.skin_pos.len() != 3 * body.nverts {
        model.skin_pos.resize(3 * body.nverts, 0.0);
    }
    if model.skin_nrm.len() != 3 * body.nverts {
        model.skin_nrm.resize(3 * body.nverts, 0.0);
    }

    let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
    mii_body_pose(model, pose, &mut rot, &mut pos);

    for i in 0..body.nverts {
        let bn = usize::from(body.vbone[i]);
        let s = model.bone_scale[bn];
        let p = &body.vpos[3 * i..3 * i + 3];
        let n = &body.vnrm[3 * i..3 * i + 3];
        let q = [p[0] * s[0], p[1] * s[1], p[2] * s[2]];
        let m = [n[0] / s[0], n[1] / s[1], n[2] / s[2]];
        let op = &mut model.skin_pos[3 * i..3 * i + 3];
        let on = &mut model.skin_nrm[3 * i..3 * i + 3];
        let mut l = 0.0f32;
        for k in 0..3 {
            op[k] = pos[bn][k] + rot[bn][k][0] * q[0] + rot[bn][k][1] * q[1] + rot[bn][k][2] * q[2];
            on[k] = rot[bn][k][0] * m[0] + rot[bn][k][1] * m[1] + rot[bn][k][2] * m[2];
            l += on[k] * on[k];
        }
        let inv = if l > 0.0 { 1.0 / libm::sqrtf(l) } else { 1.0 };
        for onk in on.iter_mut() {
            *onk *= inv;
        }
    }
}

/// Computes per-bone position (`3x4`) and normal (`3x3`) matrices for `pose`.
pub fn mii_body_matrices(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    pm: &mut [[[f32; 4]; 3]],
    nm: &mut [M33],
) {
    let Some(body) = model.body.as_deref() else {
        return;
    };
    if pm.len() < body.nbones || nm.len() < body.nbones {
        return;
    }
    let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
    mii_body_pose(model, pose, &mut rot, &mut pos);
    mii_body_matrices_posed(model, &rot, &pos, pm, nm);
}

/// Computes per-bone position (`3x4`) and normal (`3x3`) matrices from already-computed `rot` and `at`.
pub fn mii_body_matrices_posed(
    model: &MiiModel,
    rot: &[M33],
    at: &[[f32; 3]],
    pm: &mut [[[f32; 4]; 3]],
    nm: &mut [M33],
) {
    let Some(body) = model.body.as_deref() else {
        return;
    };
    for i in 0..body.nbones {
        let s = model.bone_scale[i];
        for j in 0..3 {
            for k in 0..3 {
                pm[i][j][k] = rot[i][j][k] * s[k];
                nm[i][j][k] = rot[i][j][k];
            }
            pm[i][j][3] = at[i][j];
        }
    }
}

// ---- Body LOD decimation --------------------------------------------------

fn quad_plane(q: &mut [f64], n: [f64; 3], d: f64, w: f64) {
    q[0] += w * n[0] * n[0];
    q[1] += w * n[0] * n[1];
    q[2] += w * n[0] * n[2];
    q[3] += w * n[0] * d;
    q[4] += w * n[1] * n[1];
    q[5] += w * n[1] * n[2];
    q[6] += w * n[1] * d;
    q[7] += w * n[2] * n[2];
    q[8] += w * n[2] * d;
    q[9] += w * d * d;
}

fn quad_at(a: &[f64], b: &[f64], p: &[f32]) -> f64 {
    let mut c = [0.0f64; 10];
    for k in 0..10 {
        c[k] = a[k] + b[k];
    }
    let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    c[0] * x * x
        + 2.0 * c[1] * x * y
        + 2.0 * c[2] * x * z
        + 2.0 * c[3] * x
        + c[4] * y * y
        + 2.0 * c[5] * y * z
        + 2.0 * c[6] * y
        + c[7] * z * z
        + 2.0 * c[8] * z
        + c[9]
}

fn tri_normal(a: &[f32], b: &[f32], c: &[f32]) -> [f64; 3] {
    let u = [
        f64::from(b[0]) - f64::from(a[0]),
        f64::from(b[1]) - f64::from(a[1]),
        f64::from(b[2]) - f64::from(a[2]),
    ];
    let v = [
        f64::from(c[0]) - f64::from(a[0]),
        f64::from(c[1]) - f64::from(a[1]),
        f64::from(c[2]) - f64::from(a[2]),
    ];
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

struct LodRunLayout {
    vs: usize,
    tex_mtx: usize,
    pos_w: usize,
    h0: usize,
    h1: usize,
    p0: usize,
    p1: usize,
}

fn lod_run(
    dl: &[u8],
    layout: LodRunLayout,
    world: &[f32],
    tol: &[f32],
    lod_tris: &mut [i32; MII_BODY_LODS],
    lod_err: &mut [f32; MII_BODY_LODS],
) -> MiiResult<Vec<Vec<u8>>> {
    let LodRunLayout {
        vs,
        tex_mtx,
        pos_w,
        h0,
        h1,
        p0,
        p1,
    } = layout;
    let n = tol.len();
    let mut key: Vec<(u8, u16)> = Vec::new();
    let mut canon: Vec<usize> = Vec::new();
    let mut pos: Vec<f32> = Vec::new();
    let mut scale: Vec<f32> = Vec::new();
    let mut tri: Vec<usize> = Vec::new();
    let mut traw: Vec<usize> = Vec::new();
    let mut local = 0usize;

    let mut at = p0;
    while at < p1 {
        if dl[at] == 0 {
            at += 1;
            continue;
        }
        let op = dl[at] & 0xF8;
        let cnt = usize::from(u16::from_be_bytes([dl[at + 1], dl[at + 2]]));
        at += 3;
        let mut vn = Vec::with_capacity(cnt);
        let mut vr = Vec::with_capacity(cnt);
        for _ in 0..cnt {
            let slot = dl[at];
            let pi = if pos_w == 1 {
                u16::from(dl[at + 1 + tex_mtx])
            } else {
                u16::from_be_bytes([dl[at + 1 + tex_mtx], dl[at + 2 + tex_mtx]])
            };
            let j = if let Some(idx) = key.iter().position(|&k| k == (slot, pi)) {
                idx
            } else {
                let idx = key.len();
                key.push((slot, pi));
                canon.push(at);
                pos.extend_from_slice(&world[3 * local..3 * local + 3]);
                scale.push(0.0);
                idx
            };
            vn.push(j);
            vr.push(at);
            at += vs;
            local += 1;
        }
        for v in 0..cnt.saturating_sub(2) {
            let (a, c, d) = if op == 0x90 {
                if v % 3 != 0 {
                    continue;
                }
                (v, v + 1, v + 2)
            } else if op == 0x98 {
                if v % 2 != 0 {
                    (v + 1, v, v + 2)
                } else {
                    (v, v + 1, v + 2)
                }
            } else {
                (0, v + 1, v + 2)
            };
            let nodes = [vn[a], vn[c], vn[d]];
            if nodes[0] == nodes[1] || nodes[1] == nodes[2] || nodes[0] == nodes[2] {
                continue;
            }
            tri.extend_from_slice(&nodes);
            traw.extend_from_slice(&[vr[a], vr[c], vr[d]]);
        }
    }

    let nn = key.len();
    let nt = tri.len() / 3;
    let mut q = vec![0.0f64; nn * 10];
    let mut dead = vec![0u8; nt.max(1)];

    for i in 0..nt {
        let t = &tri[3 * i..3 * i + 3];
        let mut nm = tri_normal(
            &pos[3 * t[0]..3 * t[0] + 3],
            &pos[3 * t[1]..3 * t[1] + 3],
            &pos[3 * t[2]..3 * t[2] + 3],
        );
        let l = libm::sqrt(nm[0] * nm[0] + nm[1] * nm[1] + nm[2] * nm[2]);
        if l <= 0.0 {
            continue;
        }
        for nmk in &mut nm {
            *nmk /= l;
        }
        let d0 = -(nm[0] * f64::from(pos[3 * t[0]])
            + nm[1] * f64::from(pos[3 * t[0] + 1])
            + nm[2] * f64::from(pos[3 * t[0] + 2]));
        for &tj in t {
            quad_plane(&mut q[10 * tj..10 * tj + 10], nm, d0, l / 2.0);
            scale[tj] += (l / 2.0) as f32;
        }
        for e in 0..3 {
            let a = t[e];
            let b = t[(e + 1) % 3];
            let mut shared = false;
            for m in 0..nt {
                if m == i {
                    continue;
                }
                let o = &tri[3 * m..3 * m + 3];
                if (o[0] == a || o[1] == a || o[2] == a) && (o[0] == b || o[1] == b || o[2] == b) {
                    shared = true;
                    break;
                }
            }
            if shared {
                continue;
            }
            let d = [
                f64::from(pos[3 * b]) - f64::from(pos[3 * a]),
                f64::from(pos[3 * b + 1]) - f64::from(pos[3 * a + 1]),
                f64::from(pos[3 * b + 2]) - f64::from(pos[3 * a + 2]),
            ];
            let mut sd = [
                d[1] * nm[2] - d[2] * nm[1],
                d[2] * nm[0] - d[0] * nm[2],
                d[0] * nm[1] - d[1] * nm[0],
            ];
            let sl = libm::sqrt(sd[0] * sd[0] + sd[1] * sd[1] + sd[2] * sd[2]);
            if sl <= 0.0 {
                continue;
            }
            for sdi in &mut sd {
                *sdi /= sl;
            }
            let sd_d = -(sd[0] * f64::from(pos[3 * a])
                + sd[1] * f64::from(pos[3 * a + 1])
                + sd[2] * f64::from(pos[3 * a + 2]));
            let w = 100.0 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            quad_plane(&mut q[10 * a..10 * a + 10], sd, sd_d, w);
            quad_plane(&mut q[10 * b..10 * b + 10], sd, sd_d, w);
        }
    }

    let mut alive = nt;
    let mut out = Vec::with_capacity(n);

    for lev in 0..n {
        let mut tries = 0usize;
        while alive > 2 {
            let mut best = 1e300f64;
            let mut bu: Option<usize> = None;
            let mut bv = 0usize;

            for i in 0..nt {
                if dead[i] != 0 {
                    continue;
                }
                let t = &tri[3 * i..3 * i + 3];
                for e in 0..6 {
                    let u = t[e % 3];
                    let v = t[(e % 3 + if e < 3 { 1 } else { 2 }) % 3];
                    if key[u].0 != key[v].0 {
                        continue;
                    }
                    let c = quad_at(
                        &q[10 * u..10 * u + 10],
                        &q[10 * v..10 * v + 10],
                        &pos[3 * v..3 * v + 3],
                    );
                    let c = libm::sqrt(
                        (if c > 0.0 { c } else { 0.0 }) / f64::from(scale[u] + scale[v] + 1e-6),
                    );
                    if c < best {
                        best = c;
                        bu = Some(u);
                        bv = v;
                    }
                }
            }

            let Some(bu) = bu else { break };
            if best > f64::from(tol[lev]) {
                break;
            }

            let mut ok = true;
            for i in 0..nt {
                if !ok {
                    break;
                }
                if dead[i] != 0 {
                    continue;
                }
                let t = &tri[3 * i..3 * i + 3];
                let mut h: isize = -1;
                for (j, &tj) in t.iter().enumerate() {
                    if tj == bv {
                        h = -2;
                    } else if tj == bu && h != -2 {
                        h = j as isize;
                    }
                }
                if h < 0 {
                    continue;
                }
                let mut pp = [
                    &pos[3 * t[0]..3 * t[0] + 3],
                    &pos[3 * t[1]..3 * t[1] + 3],
                    &pos[3 * t[2]..3 * t[2] + 3],
                ];
                let n0 = tri_normal(pp[0], pp[1], pp[2]);
                pp[h as usize] = &pos[3 * bv..3 * bv + 3];
                let n1 = tri_normal(pp[0], pp[1], pp[2]);
                let dot = n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2];
                let l0 = libm::sqrt(n0[0] * n0[0] + n0[1] * n0[1] + n0[2] * n0[2]);
                let l1 = libm::sqrt(n1[0] * n1[0] + n1[1] * n1[1] + n1[2] * n1[2]);
                if dot <= 0.5 * l0 * l1 {
                    ok = false;
                }
            }
            if !ok {
                tries += 1;
                if tries > 2000 {
                    break;
                }
                quad_plane(&mut q[10 * bu..10 * bu + 10], [0.0, 0.0, 0.0], 1.0, 1e6);
                continue;
            }

            let d0 = pos[3 * bu] - pos[3 * bv];
            let d1 = pos[3 * bu + 1] - pos[3 * bv + 1];
            let d2 = pos[3 * bu + 2] - pos[3 * bv + 2];
            let d = libm::sqrtf(d0 * d0 + d1 * d1 + d2 * d2);
            if d > lod_err[lev] {
                lod_err[lev] = d;
            }

            for j in 0..10 {
                q[10 * bv + j] += q[10 * bu + j];
            }
            for i in 0..nt {
                if dead[i] != 0 {
                    continue;
                }
                let mut has_v = false;
                let mut h: isize = -1;
                for j in 0..3 {
                    if tri[3 * i + j] == bv {
                        has_v = true;
                    }
                    if tri[3 * i + j] == bu {
                        h = j as isize;
                    }
                }
                if h < 0 {
                    continue;
                }
                if has_v {
                    dead[i] = 1;
                    alive -= 1;
                } else {
                    let hu = h as usize;
                    tri[3 * i + hu] = bv;
                    traw[3 * i + hu] = canon[bv];
                }
            }
        }

        let mut tv = Vec::with_capacity(3 * alive);
        let mut rep: Vec<usize> = Vec::new();
        for i in 0..nt {
            if dead[i] == 0 {
                for j in 0..3 {
                    let raw = traw[3 * i + j];
                    let v = if let Some(idx) =
                        rep.iter().position(|&r| dl[r..r + vs] == dl[raw..raw + vs])
                    {
                        idx
                    } else {
                        let idx = rep.len();
                        rep.push(raw);
                        idx
                    };
                    tv.push(v as u16);
                }
            }
        }
        let mut sv = vec![0u16; 3 * alive.max(1)];
        let mut lens = vec![0u16; alive.max(1)];
        let ns = mii_strips(&tv, alive, &mut sv, &mut lens)?;
        let mut bytes_len = h1 - h0;
        for &l in &lens[..ns] {
            bytes_len += 3 + usize::from(l) * vs;
        }
        let mut o = Vec::with_capacity(bytes_len);
        o.extend_from_slice(&dl[h0..h1]);
        let mut c = 0usize;
        for &l in &lens[..ns] {
            o.push(0x98 | 1);
            o.push((l >> 8) as u8);
            o.push(l as u8);
            for _ in 0..usize::from(l) {
                let raw = rep[usize::from(sv[c])];
                o.extend_from_slice(&dl[raw..raw + vs]);
                c += 1;
            }
        }
        out.push(o);
        lod_tris[lev] += alive as i32;
    }

    Ok(out)
}

fn lod_object(
    body: &mut MiiBody,
    k: usize,
    world: &[f32],
    tol: &[f32],
    lod_tris: &mut [i32; MII_BODY_LODS],
    lod_err: &mut [f32; MII_BODY_LODS],
) -> MiiResult<usize> {
    let dl = body.obj[k].dl_bytes();
    let dl_size = body.obj[k].dl_size as usize;
    let lo = body.obj[k].vcd;
    let mut tex_mtx = 0usize;
    for i in 1..=8 {
        tex_mtx += usize::from((lo >> i) & 1 != 0);
    }
    let pos_w = if ((lo >> 9) & 3) == 2 { 1usize } else { 2usize };
    let nrm_w = if ((lo >> 11) & 3) == 2 {
        1usize
    } else {
        2usize
    };
    let vs = 1 + tex_mtx + pos_w + nrm_w;

    let n = tol.len();
    let mut runs: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut total = [0usize; MII_BODY_LODS];
    let mut at = 0usize;
    let mut verts = 0usize;

    while at < dl_size {
        while at < dl_size && dl[at] == 0 {
            at += 1;
        }
        if at >= dl_size {
            break;
        }
        let h0 = at;
        while at < dl_size && (dl[at] == 0x20 || dl[at] == 0x28 || dl[at] == 0x30) {
            at += 5;
        }
        let h1 = at;
        let p0 = at;
        let mut rv = 0usize;
        while at < dl_size && dl[at] != 0x20 && dl[at] != 0x28 && dl[at] != 0x30 {
            if dl[at] == 0 {
                at += 1;
                continue;
            }
            let cnt = usize::from(u16::from_be_bytes([dl[at + 1], dl[at + 2]]));
            rv += cnt;
            at += 3 + cnt * vs;
        }
        let p1 = at;
        if runs.len() >= 16 {
            return Err(MiiError::Format);
        }
        let run_out = lod_run(
            dl,
            LodRunLayout {
                vs,
                tex_mtx,
                pos_w,
                h0,
                h1,
                p0,
                p1,
            },
            &world[3 * verts..],
            tol,
            lod_tris,
            lod_err,
        )?;
        for (l, buf) in run_out.iter().enumerate() {
            total[l] += buf.len();
        }
        runs.push(run_out);
        verts += rv;
    }

    for l in 0..n {
        let len = (total[l] + 31) & !31;
        let mut chunk = AlignedBuf::new_zeroed(len)?;
        let mut offset = 0usize;
        for run in &runs {
            chunk[offset..offset + run[l].len()].copy_from_slice(&run[l]);
            offset += run[l].len();
        }
        #[cfg(target_arch = "powerpc")]
        chunk.dc_flush();
        body.lod[l].dl[k] = Some(chunk);
        body.lod[l].dl_size[k] = len as u32;
    }

    Ok(verts)
}

/// Builds up to `MII_BODY_LODS` coarser display lists for `body`.
pub fn mii_body_make_lods(body: &mut MiiBody, tolerances: Option<&[f32]>) -> MiiResult<()> {
    const HALF_PIXEL: [f32; MII_BODY_LODS] = [0.57, 0.94, 1.7, 3.4];

    if body.nobjs == 0 {
        return Err(MiiError::Arg);
    }
    let tol = tolerances.unwrap_or(&HALF_PIXEL);
    let n = tol.len();
    if n == 0 || n > MII_BODY_LODS {
        return Err(MiiError::Arg);
    }
    for i in 0..n {
        if tol[i].is_nan() || tol[i] <= 0.0 || (i > 0 && tol[i] < tol[i - 1]) {
            return Err(MiiError::Arg);
        }
    }

    for l in &mut body.lod {
        *l = MiiBodyLod::default();
    }
    body.nlods = 0;

    let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    let mut at = [[0.0f32; 3]; MII_BODY_BONES];
    for i in 0..body.nbones {
        let mut r3 = [0.0; 3];
        let mut t = [0.0; 3];
        let mut sc = [0.0; 3];
        bone_local(body, None, 0.0, i, &mut r3, &mut t, &mut sc);
        let local = rot_xyz(r3);
        let parent = body.bone[i].parent;
        if parent < 0 {
            rot[i] = local;
            at[i] = t;
        } else {
            let p = parent as usize;
            rot[i] = mul33(&rot[p], &local);
            for k in 0..3 {
                at[i][k] =
                    at[p][k] + rot[p][k][0] * t[0] + rot[p][k][1] * t[1] + rot[p][k][2] * t[2];
            }
        }
    }

    let mut world = vec![0.0f32; 3 * body.nverts.max(1)];
    for i in 0..body.nverts {
        let b = usize::from(body.vbone[i]);
        let v = &body.vpos[3 * i..3 * i + 3];
        for k in 0..3 {
            world[3 * i + k] =
                at[b][k] + rot[b][k][0] * v[0] + rot[b][k][1] * v[1] + rot[b][k][2] * v[2];
        }
    }

    let mut lod_tris = [0i32; MII_BODY_LODS];
    let mut lod_err = [0.0f32; MII_BODY_LODS];
    let mut vbase = 0usize;
    let res = (|| -> MiiResult<()> {
        for k in 0..body.nobjs {
            let used = lod_object(
                body,
                k,
                &world[3 * vbase..],
                tol,
                &mut lod_tris,
                &mut lod_err,
            )?;
            vbase += used;
        }
        Ok(())
    })();
    if let Err(e) = res {
        for l in &mut body.lod {
            *l = MiiBodyLod::default();
        }
        return Err(e);
    }
    for l in 0..n {
        body.lod[l].tris = lod_tris[l];
        body.lod[l].err = lod_err[l];
    }
    body.nlods = n;
    Ok(())
}

/// Selects the body LOD level (`0..=nlods`) for a Mii `pixels_tall` on screen.
pub fn mii_body_lod_for(body: &MiiBody, pixels_tall: f32) -> i32 {
    const FROM: [f32; MII_BODY_LODS] = [90.0, 39.1, 30.5, 25.0];
    let mut l = 0usize;
    while l < body.nlods && pixels_tall < FROM[l] {
        l += 1;
    }
    l as i32
}
