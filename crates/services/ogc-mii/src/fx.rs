//! NW4R particle effects (`BREFF` / `BREFT` v5) parser and simulation engine.
//!
//! Port of HBC Reborn's `sdk/mii/miifx.c`.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::PI;

use crate::body::{mii_fx_place, mii_fx_place_in};
use crate::error::{MiiError, MiiResult};
use crate::model::{MiiModel, MiiPose};
#[cfg(target_arch = "powerpc")]
use crate::resource::read_sd_file;
use crate::resource::{AlignedBuf, MII_RES_MAX_SIZE};

pub const MII_FX_BREFF_PATH: &str = "sd:/mii/effect_nigaoe.breff";
pub const MII_FX_BREFT_PATH: &str = "sd:/mii/effect_nigaoe.breft";
pub const MII_FX_EMITTERS: usize = 256;
pub const MII_FX_TEXTURES: usize = 32;
pub const MII_FX_TRACKS: usize = 16;
pub const MII_FX_NAMES: usize = 8;
pub const MII_FX_INSTANCES: usize = 16;
pub const MII_FX_PARTICLES: usize = 128;

const K_COLOR0: u8 = 0;
const K_ALPHA0: u8 = 1;
const K_COLOR0S: u8 = 2;
const K_ALPHA0S: u8 = 3;
const K_SIZE: u8 = 10;
const K_SCALE: u8 = 11;
const K_ROTATE: u8 = 12;
const K_TEXTURE: u8 = 14;
const K_CHILD: u8 = 26;
const K_GRAVITY: u8 = 32;
const K_SPEED: u8 = 33;
const K_VORTEX: u8 = 36;
const K_SPIN: u8 = 38;
const K_EMIT_SCALE: u8 = 65;
const K_EMIT_ROTATE: u8 = 66;
const K_EMIT_TRANSLATE: u8 = 67;
const K_EMIT_EMISSION: u8 = 73;
const K_OFF: u8 = 0xFF;

const C_LOOP: u8 = 0x20;
const C_TURN: u8 = 0x40;
const C_FIT: u8 = 0x80;

/// Curve keyframe entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiiFxKey {
    pub frame: u16,
    pub interp: u8,
    pub random: bool,
    pub child: u8,
    pub ref_idx: u16,
    pub v: [f32; 6],
}

/// Random range entry attached to a curve.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiiFxRange {
    pub lo: [f32; 6],
    pub span: [f32; 6],
    pub sign: u8,
}

/// Single animation or field curve track.
#[derive(Clone, Copy, Debug)]
pub struct MiiFxCurve {
    pub kind: u8,
    pub ctype: u8,
    pub mask: u8,
    pub flags: u8,
    pub loop_count: u8,
    pub coord: u8,
    pub target: u8,
    pub frames: u16,
    pub nkeys: u16,
    pub nranges: u16,
    pub key: u32,
    pub range: u32,
    pub dir: [f32; 3],
    pub ref_idx: [i16; MII_FX_NAMES],
}

impl Default for MiiFxCurve {
    fn default() -> Self {
        Self {
            kind: K_OFF,
            ctype: 0,
            mask: 0,
            flags: 0,
            loop_count: 0,
            coord: 0,
            target: 0,
            frames: 0,
            nkeys: 0,
            nranges: 0,
            key: 0,
            range: 0,
            dir: [0.0; 3],
            ref_idx: [-1; MII_FX_NAMES],
        }
    }
}

/// Parsed NW4R emitter definition.
#[derive(Clone, Debug)]
pub struct MiiFxEmitter {
    pub name: [u8; 32],
    pub name_len: u8,
    pub common: u32,
    pub emit_flag: u32,
    pub emit_life: u16,
    pub ptcl_life: u16,
    pub start: u16,
    pub interval: u16,
    pub div: u16,
    pub life_rnd: i8,
    pub emit_rnd: i8,
    pub vel_rnd: i8,
    pub size_rnd: i8,
    pub emit: f32,
    pub param: [f32; 6],
    pub v_radial: f32,
    pub v_yaxis: f32,
    pub v_random: f32,
    pub v_normal: f32,
    pub v_normal_cone: f32,
    pub v_spec: f32,
    pub v_spec_cone: f32,
    pub spec_dir: [f32; 3],
    pub scale: [f32; 3],
    pub rot: [f32; 3],
    pub trans: [f32; 3],
    pub seed: u32,
    pub bb: u8,
    pub draw: u16,
    pub cmp: [u8; 3],
    pub ref_val: [u8; 2],
    pub blend: [u8; 4],
    pub zfunc: u8,
    pub color: [[u8; 4]; 2],
    pub size: [f32; 2],
    pub pscale: [f32; 2],
    pub prot: [f32; 3],
    pub wrap: u16,
    pub tex: i32,
    pub ntracks: usize,
    pub ninit: usize,
    pub nemit_tracks: usize,
    pub track: u32,
}

impl Default for MiiFxEmitter {
    fn default() -> Self {
        Self {
            name: [0; 32],
            name_len: 0,
            common: 0,
            emit_flag: 0,
            emit_life: 0,
            ptcl_life: 0,
            start: 0,
            interval: 0,
            div: 0,
            life_rnd: 0,
            emit_rnd: 0,
            vel_rnd: 0,
            size_rnd: 0,
            emit: 0.0,
            param: [0.0; 6],
            v_radial: 0.0,
            v_yaxis: 0.0,
            v_random: 0.0,
            v_normal: 0.0,
            v_normal_cone: 0.0,
            v_spec: 0.0,
            v_spec_cone: 0.0,
            spec_dir: [0.0; 3],
            scale: [1.0; 3],
            rot: [0.0; 3],
            trans: [0.0; 3],
            seed: 0,
            bb: 0,
            draw: 0,
            cmp: [0; 3],
            ref_val: [0; 2],
            blend: [0; 4],
            zfunc: 0,
            color: [[0; 4]; 2],
            size: [0.0; 2],
            pscale: [1.0; 2],
            prot: [0.0; 3],
            wrap: 0,
            tex: -1,
            ntracks: 0,
            ninit: 0,
            nemit_tracks: 0,
            track: 0,
        }
    }
}

impl MiiFxEmitter {
    /// Returns the emitter name as a UTF-8 string slice.
    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("")
    }
}

/// Texture loaded from `effect_nigaoe.breft`.
#[derive(Clone, Debug, Default)]
pub struct MiiFxTex {
    pub name: [u8; 24],
    pub name_len: u8,
    pub w: u16,
    pub h: u16,
    pub fmt: u8,
    pub size: u32,
    pub(crate) gx: Option<AlignedBuf>,
}

impl MiiFxTex {
    /// Returns the texture name as a UTF-8 string slice.
    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("")
    }

    /// Returns the raw GX texture bytes (`None` if format is unsupported for drawing).
    pub fn gx_bytes(&self) -> Option<&[u8]> {
        self.gx.as_deref().map(|b| &b[..self.size as usize])
    }
}

/// Loaded NW4R particle effect bank (`BREFF` + optional `BREFT`).
#[derive(Clone, Debug, Default)]
pub struct MiiFx {
    pub nemitters: usize,
    pub emitter: Vec<MiiFxEmitter>,
    pub ntex: usize,
    pub tex: Vec<MiiFxTex>,
    pub curve: Vec<MiiFxCurve>,
    pub key: Vec<MiiFxKey>,
    pub range: Vec<MiiFxRange>,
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
        let f = f32::from_bits(self.rd32(at));
        if f.is_finite() && f > -1e6 && f < 1e6 {
            f
        } else {
            0.0
        }
    }

    fn rdname<const N: usize>(
        &mut self,
        at: usize,
        len: usize,
        end: usize,
    ) -> Option<([u8; N], u8)> {
        if len < 1 || len > N || end > self.d.len() || at > end || len > end - at {
            return None;
        }
        if self.d[at + len - 1] != 0 {
            return None;
        }
        let s = core::str::from_utf8(&self.d[at..at + len - 1]).ok()?;
        let mut out = [0u8; N];
        out[..s.len()].copy_from_slice(s.as_bytes());
        Some((out, s.len() as u8))
    }
}

fn name_table(b: &mut Buf<'_>, magic: &[u8; 4]) -> Option<(usize, usize, usize)> {
    if b.d.len() < 0x20
        || &b.d[..4] != magic
        || b.rd16(4) != 0xFEFF
        || b.rd16(6) != 5
        || (b.rd32(8) as usize) > b.d.len()
    {
        return None;
    }
    let hs = usize::from(b.rd16(0x0C));
    if hs < 0x10 || !b.check(hs, 0x10) || &b.d[hs..hs + 4] != magic {
        return None;
    }
    let proj = hs + 8;
    let phs = b.rd32(proj) as usize;
    if !(0x10..=0x400).contains(&phs) {
        return None;
    }
    let nt = proj + phs;
    let ts = b.rd32(nt) as usize;
    if ts < 8 || !b.check(nt, ts) {
        return None;
    }
    Some((nt, nt + ts, usize::from(b.rd16(nt + 4))))
}

fn table_entry<const N: usize>(
    b: &mut Buf<'_>,
    nt: usize,
    end: usize,
    at: &mut usize,
) -> Option<([u8; N], u8, usize, usize)> {
    let q = *at;
    let len = usize::from(b.rd16(q));
    let (name, nlen) = b.rdname::<N>(q + 2, len, end)?;
    if end - q - 2 - len < 8 {
        return None;
    }
    let off = b.rd32(q + 2 + len) as usize;
    let size = b.rd32(q + 6 + len) as usize;
    if off > b.d.len() - nt || !b.check(nt + off, size) {
        return None;
    }
    *at = q + 10 + len;
    Some((name, nlen, nt + off, size))
}

fn level_size(fmt: u8, w: usize, h: usize) -> usize {
    const BW: [usize; 7] = [8, 8, 8, 4, 4, 4, 4];
    const BH: [usize; 7] = [8, 4, 4, 4, 4, 4, 4];
    const BITS: [usize; 7] = [4, 8, 8, 16, 16, 16, 32];
    let (x, y, p) = if fmt == 14 {
        (8, 8, 4)
    } else if usize::from(fmt) <= 6 {
        let f = usize::from(fmt);
        (BW[f], BH[f], BITS[f])
    } else {
        return 0;
    };
    w.div_ceil(x) * x * (h.div_ceil(y) * y) * p / 8
}

fn read_textures(fx: &mut MiiFx, b: &mut Buf<'_>) -> MiiResult<()> {
    let (nt, end, n) = name_table(b, b"REFT").ok_or(MiiError::Format)?;
    if n > MII_FX_TEXTURES {
        return Err(MiiError::Format);
    }
    let mut at = nt + 8;
    fx.tex.reserve_exact(n);
    for _ in 0..n {
        let (name, name_len, data, _) =
            table_entry::<24>(b, nt, end, &mut at).ok_or(MiiError::Format)?;
        if !b.check(data, 0x20) {
            return Err(MiiError::Format);
        }
        let w = usize::from(b.rd16(data + 4));
        let h = usize::from(b.rd16(data + 6));
        let fmt = b.rd8(data + 0x0C);
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            return Err(MiiError::Format);
        }
        let lsz = level_size(fmt, w, h);
        let mut t = MiiFxTex {
            name,
            name_len,
            w: w as u16,
            h: h as u16,
            fmt,
            size: lsz as u32,
            gx: None,
        };
        if lsz > 0 {
            if (b.rd32(data + 8) as usize) < lsz || !b.check(data + 0x20, lsz) {
                return Err(MiiError::Format);
            }
            t.gx = Some(AlignedBuf::copy_padded(
                &b.d[data + 0x20..data + 0x20 + lsz],
            )?);
        }
        fx.tex.push(t);
    }
    fx.ntex = fx.tex.len();
    Ok(())
}

fn find_tex(fx: &MiiFx, name: &str) -> i32 {
    for (i, t) in fx.tex.iter().enumerate() {
        if t.name_str() == name {
            return i as i32;
        }
    }
    -1
}

fn kind_ok(kind: u8, ctype: u8) -> bool {
    match kind {
        K_COLOR0 | K_ALPHA0 | K_COLOR0S | K_ALPHA0S => ctype == 0,
        K_ROTATE | K_EMIT_ROTATE => ctype == 3 || ctype == 6,
        K_SIZE | K_SCALE | K_GRAVITY | K_SPEED | K_VORTEX | K_SPIN | K_EMIT_SCALE
        | K_EMIT_TRANSLATE | K_EMIT_EMISSION => ctype == 3,
        K_TEXTURE => ctype == 4,
        K_CHILD => ctype == 5,
        _ => false,
    }
}

fn read_curve(fx: &mut MiiFx, b: &mut Buf<'_>, c: usize, size: usize) -> MiiResult<()> {
    if size < 0x20 {
        return Err(MiiError::Format);
    }
    let mut t = [0usize; 5];
    let mut sum = 0x20usize;
    for (i, slot) in t.iter_mut().enumerate() {
        let sz = b.rd32(c + 0x0C + 4 * i) as usize;
        if sz > size - sum {
            return Err(MiiError::Format);
        }
        *slot = sz;
        sum += sz;
    }

    let ctype = b.rd8(c + 2);
    let mut cv = MiiFxCurve {
        kind: b.rd8(c + 1),
        ctype,
        mask: b.rd8(c + 3) & 0x3F,
        flags: b.rd8(c + 4),
        loop_count: b.rd8(c + 5),
        frames: b.rd16(c + 8),
        key: fx.key.len() as u32,
        range: fx.range.len() as u32,
        ..MiiFxCurve::default()
    };
    let pc = cv.mask.count_ones() as usize;
    if b.rd8(c) != 0xAC || !kind_ok(cv.kind, ctype) || (ctype == 0 && pc > 4) {
        cv.kind = K_OFF;
        fx.curve.push(cv);
        return Ok(());
    }

    let vb = match ctype {
        0 => pc,
        4 => 4,
        5 => 10,
        _ => 4 * pc,
    };
    let ksz = (8 + vb + 1) & !1;
    let mut at = c + 0x20;

    if t[0] >= 4 {
        let n = usize::from(b.rd16(at));
        if n.checked_mul(ksz).is_none_or(|need| need > t[0] - 4) {
            return Err(MiiError::Format);
        }
        for k in 0..n {
            let q = at + 4 + k * ksz;
            let v = q + 8;
            let mut key = MiiFxKey {
                frame: b.rd16(q),
                interp: (b.rd16(q + 2) & 3) as u8,
                ..MiiFxKey::default()
            };
            if ctype == 4 {
                key.ref_idx = b.rd16(v + 2);
            } else if ctype == 5 {
                key.child = b.rd8(v + 6);
                key.ref_idx = b.rd16(v + 8);
            } else if (b.rd8(q + 6) & 1) != 0 {
                key.random = true;
                key.ref_idx = b.rd16(v);
            } else {
                let mut j = 0usize;
                for (i, value) in key.v.iter_mut().enumerate() {
                    if (cv.mask >> i) & 1 != 0 {
                        *value = if ctype == 0 {
                            f32::from(b.rd8(v + j))
                        } else {
                            b.rdf(v + 4 * j)
                        };
                        j += 1;
                    }
                }
            }
            fx.key.push(key);
        }
        cv.nkeys = n as u16;
    }
    at += t[0];

    let rsz = match ctype {
        0 => 2 * pc,
        3 => 8 * pc,
        6 => 8 * pc + 4,
        _ => 0,
    };
    if t[1] >= 4 && rsz > 0 {
        let n = usize::from(b.rd16(at));
        if n.checked_mul(rsz).is_none_or(|need| need > t[1] - 4) {
            return Err(MiiError::Format);
        }
        for k in 0..n {
            let q = at + 4 + k * rsz;
            let mut r = MiiFxRange::default();
            let mut j = 0usize;
            for i in 0..6 {
                if (cv.mask >> i) & 1 != 0 {
                    if ctype == 0 {
                        let base = f32::from(b.rd8(q + 2 * j));
                        let range = f32::from(b.rd8(q + 2 * j + 1));
                        r.lo[i] = base - range;
                        r.span[i] = 2.0 * range;
                    } else {
                        r.lo[i] = b.rdf(q + 8 * j);
                        r.span[i] = b.rdf(q + 8 * j + 4) * 65536.0;
                    }
                    j += 1;
                }
            }
            if ctype == 6 {
                r.sign = b.rd8(q + 8 * pc);
            }
            fx.range.push(r);
        }
        cv.nranges = n as u16;
    }

    for k in 0..usize::from(cv.nkeys) {
        let key = &mut fx.key[cv.key as usize + k];
        if key.random && key.ref_idx >= cv.nranges {
            key.random = false;
        }
    }

    at += t[1] + t[2];
    if t[3] >= 4 {
        let n = usize::from(b.rd16(at));
        if n > (t[3] - 4) / 4 {
            return Err(MiiError::Format);
        }
        let mut q = at + 4 + 4 * n;
        let mut indices = cv.ref_idx.iter_mut();
        for _ in 0..n {
            let len = usize::from(b.rd16(q));
            let (nbuf, nlen) = b
                .rdname::<32>(q + 2, len, at + t[3])
                .ok_or(MiiError::Format)?;
            let name = core::str::from_utf8(&nbuf[..usize::from(nlen)]).unwrap_or("");
            if let Some(index) = indices.next() {
                *index = if ctype == 4 {
                    find_tex(fx, name) as i16
                } else {
                    mii_fx_find(fx, name) as i16
                };
            }
            q += 2 + len;
        }
    }
    at += t[3];

    if cv.kind == K_GRAVITY && t[4] >= 0x12 {
        for (i, component) in cv.dir.iter_mut().enumerate() {
            *component = b.rdf(at + 4 + 4 * i);
        }
        cv.coord = b.rd8(at + 0x10);
        cv.target = b.rd8(at + 0x11);
    } else if cv.kind == K_SPIN && t[4] >= 0x12 {
        cv.coord = b.rd8(at + 0x10);
        cv.target = b.rd8(at + 0x11);
    } else if cv.kind == K_VORTEX && t[4] >= 0x1A {
        cv.coord = b.rd8(at + 0x18);
        cv.target = b.rd8(at + 0x19);
    }

    if b.bad {
        return Err(MiiError::Format);
    }
    fx.curve.push(cv);
    Ok(())
}

fn read_emitter(fx: &mut MiiFx, b: &mut Buf<'_>, idx: usize) -> MiiResult<()> {
    const D: usize = 8;
    const DS: usize = D + 0xA0;
    const P: usize = 0x14C;

    let psz = b.rd32(0x148) as usize;
    if b.rd32(4) != 0x140 || !(0x7C..=0x400).contains(&psz) || !b.check(0, P + psz + 8) {
        return Err(MiiError::Format);
    }

    let mut e = MiiFxEmitter {
        name: fx.emitter[idx].name,
        name_len: fx.emitter[idx].name_len,
        common: b.rd32(D),
        emit_flag: b.rd32(D + 4),
        emit_life: b.rd16(D + 8),
        ptcl_life: b.rd16(D + 0x0A),
        life_rnd: b.rd8(D + 0x0C) as i8,
        emit_rnd: b.rd8(D + 0x0F) as i8,
        emit: b.rdf(D + 0x10),
        start: b.rd16(D + 0x14),
        interval: b.rd16(D + 0x18),
        div: b.rd16(D + 0x34),
        vel_rnd: b.rd8(D + 0x36) as i8,
        v_radial: b.rdf(D + 0x38),
        v_yaxis: b.rdf(D + 0x3C),
        v_random: b.rdf(D + 0x40),
        v_normal: b.rdf(D + 0x44),
        v_normal_cone: b.rdf(D + 0x48),
        v_spec: b.rdf(D + 0x4C),
        v_spec_cone: b.rdf(D + 0x50),
        seed: b.rd32(D + 0x88),
        bb: b.rd8(D + 0x8D),
        draw: b.rd16(DS),
        cmp: [b.rd8(DS + 2) & 7, b.rd8(DS + 3) & 7, b.rd8(DS + 4) & 3],
        blend: [
            b.rd8(DS + 0x58) & 3,
            b.rd8(DS + 0x59) & 7,
            b.rd8(DS + 0x5A) & 7,
            b.rd8(DS + 0x5B) & 15,
        ],
        zfunc: b.rd8(DS + 0x64) & 7,
        wrap: b.rd16(P + 0x74),
        ref_val: [b.rd8(P + 0x77), b.rd8(P + 0x78)],
        size_rnd: b.rd8(P + 0x79) as i8,
        tex: -1,
        ..MiiFxEmitter::default()
    };

    for (i, param) in e.param.iter_mut().enumerate() {
        *param = b.rdf(D + 0x1C + 4 * i);
    }
    for i in 0..3 {
        e.spec_dir[i] = b.rdf(D + 0x54 + 4 * i);
        e.scale[i] = b.rdf(D + 0x60 + 4 * i);
        e.rot[i] = b.rdf(D + 0x6C + 4 * i);
        e.trans[i] = b.rdf(D + 0x78 + 4 * i);
        e.prot[i] = b.rdf(P + 0x20 + 4 * i);
    }
    for i in 0..4 {
        e.color[0][i] = b.rd8(P + i);
        e.color[1][i] = b.rd8(P + 4 + i);
    }
    for i in 0..2 {
        e.size[i] = b.rdf(P + 0x10 + 4 * i);
        e.pscale[i] = b.rdf(P + 0x18 + 4 * i);
    }

    let tlen = usize::from(b.rd16(P + 0x7A));
    if tlen > 1 {
        let (nbuf, nlen) = b
            .rdname::<32>(P + 0x7C, tlen, P + psz)
            .ok_or(MiiError::Format)?;
        let tex_name = core::str::from_utf8(&nbuf[..usize::from(nlen)]).unwrap_or("");
        e.tex = find_tex(fx, tex_name);
    }

    let mut c = P + psz;
    let mut n = [0usize; 2];
    let mut init = [0usize; 2];
    let mut sizes = [[0usize; MII_FX_TRACKS]; 2];
    for l in 0..2 {
        n[l] = usize::from(b.rd16(c));
        init[l] = usize::from(b.rd16(c + 2));
        if n[l] > MII_FX_TRACKS || init[l] > n[l] {
            return Err(MiiError::Format);
        }
        for (i, slot) in sizes[l].iter_mut().enumerate().take(n[l]) {
            *slot = b.rd32(c + 4 + 4 * n[l] + 4 * i) as usize;
        }
        c += 4 + 8 * n[l];
    }
    if b.bad {
        return Err(MiiError::Format);
    }
    e.track = fx.curve.len() as u32;
    e.ntracks = n[0];
    e.ninit = init[0];
    e.nemit_tracks = n[1];
    fx.emitter[idx] = e;

    for l in 0..2 {
        for &sz in sizes[l].iter().take(n[l]) {
            if !b.check(c, sz) {
                return Err(MiiError::Format);
            }
            read_curve(fx, b, c, sz)?;
            c += sz;
        }
    }
    if b.bad { Err(MiiError::Format) } else { Ok(()) }
}

impl MiiFx {
    /// Parses and attaches `breff` (`REFF`) and optional `breft` (`REFT`) binaries.
    pub fn attach(breff: &[u8], breft: Option<&[u8]>) -> MiiResult<Self> {
        if breff.len() > MII_RES_MAX_SIZE || breft.is_some_and(|t| t.len() > MII_RES_MAX_SIZE) {
            return Err(MiiError::Format);
        }
        let mut fx = Self::default();
        if let Some(tbytes) = breft {
            let mut tb = Buf::new(tbytes);
            read_textures(&mut fx, &mut tb)?;
        }
        let mut b = Buf::new(breff);
        let (nt, end, n) = name_table(&mut b, b"REFF").ok_or(MiiError::Format)?;
        if n == 0 || n > MII_FX_EMITTERS {
            return Err(MiiError::Format);
        }
        fx.emitter = vec![MiiFxEmitter::default(); n];
        let mut at = nt + 8;
        for em in &mut fx.emitter {
            let (name, nlen, _, _) =
                table_entry::<32>(&mut b, nt, end, &mut at).ok_or(MiiError::Format)?;
            em.name = name;
            em.name_len = nlen;
        }
        fx.nemitters = n;

        at = nt + 8;
        for i in 0..n {
            let (_, _, data, size) =
                table_entry::<32>(&mut b, nt, end, &mut at).ok_or(MiiError::Format)?;
            let mut eb = Buf::new(&breff[data..data + size]);
            read_emitter(&mut fx, &mut eb, i)?;
        }
        Ok(fx)
    }

    /// Loads `effect_nigaoe.breff` and `.breft` from Wii SD storage.
    #[cfg(target_arch = "powerpc")]
    pub fn load(breff_path: Option<&str>, breft_path: Option<&str>) -> MiiResult<Self> {
        let eff = read_sd_file(breff_path.unwrap_or(MII_FX_BREFF_PATH), MII_RES_MAX_SIZE)?;
        let tex = read_sd_file(breft_path.unwrap_or(MII_FX_BREFT_PATH), MII_RES_MAX_SIZE)?;
        Self::attach(&eff, Some(&tex))
    }

    /// Returns the index of emitter `name`, if present.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.emitter.iter().position(|e| e.name_str() == name)
    }
}

/// Parses and attaches `breff` and optional `breft` effect archives.
pub fn mii_fx_attach(breff: &[u8], breft: Option<&[u8]>) -> MiiResult<MiiFx> {
    MiiFx::attach(breff, breft)
}

/// Loads `effect_nigaoe.breff` and `.breft` from Wii SD storage.
#[cfg(target_arch = "powerpc")]
pub fn mii_fx_load(breff_path: Option<&str>, breft_path: Option<&str>) -> MiiResult<MiiFx> {
    MiiFx::load(breff_path, breft_path)
}

/// Returns the emitter index for `name`, or `-1`.
pub fn mii_fx_find(fx: &MiiFx, name: &str) -> i32 {
    fx.find(name).map_or(-1, |i| i as i32)
}

// ---- Simulation ------------------------------------------------------------

#[inline]
fn mix_u32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    h
}

#[inline]
fn rnd(s: &mut u32) -> u32 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    x
}

#[inline]
fn rnd01(s: &mut u32) -> f32 {
    ((rnd(s) >> 8) as f32) * (1.0 / 16777216.0)
}

#[inline]
fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn norm3(v: &mut [f32; 3]) -> f32 {
    let l = libm::sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    if l > 1e-12 {
        v[0] /= l;
        v[1] /= l;
        v[2] /= l;
    }
    l
}

fn rot_mtx(r: [f32; 3]) -> [[f32; 3]; 3] {
    let (cx, sx) = (libm::cosf(r[0]), libm::sinf(r[0]));
    let (cy, sy) = (libm::cosf(r[1]), libm::sinf(r[1]));
    let (cz, sz) = (libm::cosf(r[2]), libm::sinf(r[2]));
    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
}

fn place_mtx(a: &[[f32; 4]; 3], s: [f32; 3], r: [f32; 3], t: [f32; 3]) -> [[f32; 4]; 3] {
    let rm = rot_mtx(r);
    let mut l = [[0.0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            l[i][j] = rm[i][j] * s[j];
        }
        l[i][3] = t[i];
    }
    let mut o = [[0.0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..4 {
            o[i][j] = a[i][0] * l[0][j]
                + a[i][1] * l[1][j]
                + a[i][2] * l[2][j]
                + if j == 3 { a[i][3] } else { 0.0 };
        }
    }
    o
}

#[inline]
fn xpoint(m: &[[f32; 4]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2] + m[0][3],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2] + m[1][3],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2] + m[2][3],
    ]
}

#[inline]
fn xdir(m: &[[f32; 4]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn turn(v: &mut [f32; 3], k: [f32; 3], angle: f32) {
    let c = libm::cosf(angle);
    let s = libm::sinf(angle);
    let d = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
    let o = [
        v[0] * c + (k[1] * v[2] - k[2] * v[1]) * s + k[0] * d * (1.0 - c),
        v[1] * c + (k[2] * v[0] - k[0] * v[2]) * s + k[1] * d * (1.0 - c),
        v[2] * c + (k[0] * v[1] - k[1] * v[0]) * s + k[2] * d * (1.0 - c),
    ];
    *v = o;
}

fn rnd_unit(r: &mut u32) -> [f32; 3] {
    let z = 2.0 * rnd01(r) - 1.0;
    let a = 2.0 * PI * rnd01(r);
    let s = libm::sqrtf((1.0 - z * z).max(0.0));
    [s * libm::cosf(a), z, s * libm::sinf(a)]
}

fn cone(dir: [f32; 3], angle: f32, r: &mut u32) -> [f32; 3] {
    let angle = clampf(angle, 0.0, PI);
    if angle <= 0.0 {
        return dir;
    }
    let c = 1.0 - rnd01(r) * (1.0 - libm::cosf(angle));
    let s = libm::sqrtf(clampf(1.0 - c * c, 0.0, 1.0));
    let a = 2.0 * PI * rnd01(r);
    let mut u = if libm::fabsf(dir[0]) < 0.9 {
        [0.0, dir[2], -dir[1]]
    } else {
        [-dir[2], 0.0, dir[0]]
    };
    norm3(&mut u);
    let w = [
        dir[1] * u[2] - dir[2] * u[1],
        dir[2] * u[0] - dir[0] * u[2],
        dir[0] * u[1] - dir[1] * u[0],
    ];
    let (ca, sa) = (libm::cosf(a), libm::sinf(a));
    [
        dir[0] * c + (u[0] * ca + w[0] * sa) * s,
        dir[1] * c + (u[1] * ca + w[1] * sa) * s,
        dir[2] * c + (u[2] * ca + w[2] * sa) * s,
    ]
}

fn curve_frame(c: &MiiFxCurve, age: i32, life: i32) -> f32 {
    let p = f32::from(c.frames) - 1.0;
    if p <= 0.0 {
        return 0.0;
    }
    let mut f = age as f32;
    if (c.flags & C_FIT) != 0 {
        f = if life > 1 {
            f * p / ((life - 1) as f32)
        } else {
            0.0
        };
    }
    if (c.flags & C_LOOP) != 0 || (c.loop_count > 1 && f < p * f32::from(c.loop_count)) {
        let k = libm::floorf(f / p);
        f -= k * p;
        if (c.flags & C_TURN) != 0 && libm::fmodf(k, 2.0) >= 1.0 {
            f = p - f;
        }
    }
    if f < p { f } else { p }
}

fn key_value(fx: &MiiFx, c: &MiiFxCurve, i: usize, seed: u32) -> [f32; 6] {
    let k = &fx.key[c.key as usize + i];
    if !k.random {
        return k.v;
    }
    let r = &fx.range[c.range as usize + usize::from(k.ref_idx)];
    let mut h = mix_u32(seed.wrapping_add(0x9E37_79B9u32.wrapping_mul((i + 1) as u32)));
    let mut out = [0.0f32; 6];
    for (j, slot) in out.iter_mut().enumerate() {
        h = mix_u32(h.wrapping_add(j as u32));
        *slot = r.lo[j] + r.span[j] * ((h >> 8) as f32) * (1.0 / 16777216.0);
    }
    if r.sign != 0 && (mix_u32(h) & 1) != 0 {
        for slot in &mut out {
            *slot = -*slot;
        }
    }
    out
}

fn key_at(fx: &MiiFx, c: &MiiFxCurve, f: f32) -> usize {
    let keys = &fx.key[c.key as usize..c.key as usize + usize::from(c.nkeys)];
    let mut i = 0usize;
    while i + 1 < keys.len() && f32::from(keys[i + 1].frame) <= f {
        i += 1;
    }
    i
}

fn curve_value(fx: &MiiFx, c: &MiiFxCurve, f: f32, seed: u32) -> Option<[f32; 6]> {
    if c.nkeys == 0 {
        return None;
    }
    let keys = &fx.key[c.key as usize..c.key as usize + usize::from(c.nkeys)];
    let i = key_at(fx, c, f);
    let mut a = key_value(fx, c, i, seed);
    if i + 1 < keys.len()
        && f > f32::from(keys[i].frame)
        && keys[i + 1].frame > keys[i].frame
        && keys[i].interp != 2
    {
        let mut t = clampf(
            (f - f32::from(keys[i].frame)) / f32::from(keys[i + 1].frame - keys[i].frame),
            0.0,
            1.0,
        );
        if keys[i].interp == 1 {
            t = t * t * (3.0 - 2.0 * t);
        }
        let b = key_value(fx, c, i + 1, seed);
        for j in 0..6 {
            a[j] += (b[j] - a[j]) * t;
        }
    }
    Some(a)
}

#[derive(Clone, Copy, Debug)]
struct MiiFxInst {
    emitter: i16,
    gen_id: u16,
    tick: u32,
    serial: u32,
    stepped: u32,
    rng: u32,
    at: [[f32; 4]; 3],
    accum: f32,
    emitted: bool,
}

impl Default for MiiFxInst {
    fn default() -> Self {
        Self {
            emitter: -1,
            gen_id: 0,
            tick: 0,
            serial: 0,
            stepped: 0,
            rng: 0,
            at: IDENT,
            accum: 0.0,
            emitted: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct MiiFxPtcl {
    emitter: i16,
    tex: i16,
    age: u16,
    life: u16,
    serial: u32,
    seed: u32,
    pos: [f32; 3],
    vel: [f32; 3],
    m: [[f32; 4]; 3],
    at: [[f32; 3]; 3],
    size: [f32; 2],
    scale: [f32; 2],
    rot: [f32; 3],
    color: [[f32; 4]; 2],
}

impl Default for MiiFxPtcl {
    fn default() -> Self {
        Self {
            emitter: -1,
            tex: -1,
            age: 0,
            life: 0,
            serial: 0,
            seed: 0,
            pos: [0.0; 3],
            vel: [0.0; 3],
            m: IDENT,
            at: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            size: [0.0; 2],
            scale: [1.0; 2],
            rot: [0.0; 3],
            color: [[0.0; 4]; 2],
        }
    }
}

/// Snapshot of one live particle for CPU inspection or GPU billboard rendering.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiiFxParticle {
    pub pos: [f32; 3],
    pub size: [f32; 2],
    pub rot: f32,
    pub color: [u8; 4],
    pub color2: [u8; 3],
    pub tex: i32,
    pub emitter: i32,
    pub age: i32,
    pub life: i32,
    pub hidden: bool,
}

const IDENT: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

/// Fixed-pool runtime state for playing `MiiFx` emitters and particles.
#[derive(Clone, Debug)]
pub struct MiiFxState {
    pub(crate) fx: Option<Arc<MiiFx>>,
    pub seed: u32,
    pub serial: u32,
    pub frame: u32,
    pub gen_id: u16,
    pub frac: f32,
    pub replaced: u32,
    inst: [MiiFxInst; MII_FX_INSTANCES],
    ptcl: [MiiFxPtcl; MII_FX_PARTICLES],
}

impl Default for MiiFxState {
    fn default() -> Self {
        Self {
            fx: None,
            seed: 0,
            serial: 0,
            frame: 0,
            gen_id: 0,
            frac: 0.0,
            replaced: 0,
            inst: [MiiFxInst::default(); MII_FX_INSTANCES],
            ptcl: [MiiFxPtcl::default(); MII_FX_PARTICLES],
        }
    }
}

#[cfg(target_arch = "powerpc")]
pub(crate) struct ParticleDrawInfo {
    pub(crate) emitter: usize,
    pub(crate) texture: i16,
    pub(crate) pos: [f32; 3],
    pub(crate) vel: [f32; 3],
    pub(crate) size: [f32; 2],
    pub(crate) scale: [f32; 2],
    pub(crate) rot_z: f32,
    pub(crate) color: [[f32; 4]; 2],
}

impl MiiFxState {
    /// Creates an initialized effect player for `fx` with PRNG `seed`.
    pub fn new(fx: Arc<MiiFx>, seed: u32) -> Self {
        let mut s = Self::default();
        s.init(fx, seed);
        s
    }

    /// Resets all active emitters and particles and binds `fx` with `seed`.
    pub fn init(&mut self, fx: Arc<MiiFx>, seed: u32) {
        *self = Self {
            fx: Some(fx),
            seed,
            ..Self::default()
        };
    }

    /// Starts `emitter` placed at `at` (or identity). Returns an instance handle (`> 0`).
    pub fn play(&mut self, emitter: usize, at: Option<&[[f32; 4]; 3]>) -> MiiResult<i32> {
        let Some(fx) = &self.fx else {
            return Err(MiiError::Arg);
        };
        if emitter >= fx.nemitters {
            return Err(MiiError::Arg);
        }
        let slot = self.start_emitter(emitter, at.unwrap_or(&IDENT));
        Ok((i32::from(self.inst[slot].gen_id) << 8) | (slot as i32))
    }

    /// Moves a playing emitter instance to `at`.
    pub fn move_emitter(&mut self, handle: i32, at: Option<&[[f32; 4]; 3]>) {
        if let Some(slot) = self.resolve_handle(handle) {
            self.inst[slot].at = *at.unwrap_or(&IDENT);
        }
    }

    /// Stops an emitter instance from spawning new particles (existing ones live on).
    pub fn stop(&mut self, handle: i32) {
        if let Some(slot) = self.resolve_handle(handle) {
            self.inst[slot].emitter = -1;
        }
    }

    /// Returns `true` while `handle` is still emitting.
    pub fn playing(&self, handle: i32) -> bool {
        self.resolve_handle(handle).is_some()
    }

    /// Advances simulation by `frames` (`60` per second, capped at `8` per step).
    pub fn step(&mut self, frames: f32) {
        if self.fx.is_none() || frames.is_nan() || frames <= 0.0 {
            return;
        }
        self.frac += if frames < 8.0 { frames } else { 8.0 };
        for _ in 0..8 {
            if self.frac < 1.0 {
                break;
            }
            self.frac -= 1.0;
            self.step_one();
        }
    }

    /// Collects live particles oldest-first into `out` (up to `max`), returning total live count.
    pub fn particles(&self, out: Option<&mut Vec<MiiFxParticle>>, max: usize) -> usize {
        let Some(fx) = &self.fx else {
            return 0;
        };
        let mut idx = [0usize; MII_FX_PARTICLES];
        let n = self.ordered_indices(&mut idx);
        if let Some(buf) = out {
            buf.clear();
            for &pi in &idx[..n.min(max)] {
                let p = &self.ptcl[pi];
                let e = &fx.emitter[p.emitter as usize];
                buf.push(MiiFxParticle {
                    pos: p.pos,
                    size: [p.size[0] * p.scale[0], p.size[1] * p.scale[1]],
                    rot: p.rot[2],
                    color: [
                        (p.color[0][0] + 0.5) as u8,
                        (p.color[0][1] + 0.5) as u8,
                        (p.color[0][2] + 0.5) as u8,
                        (p.color[0][3] + 0.5) as u8,
                    ],
                    color2: [
                        (p.color[1][0] + 0.5) as u8,
                        (p.color[1][1] + 0.5) as u8,
                        (p.color[1][2] + 0.5) as u8,
                    ],
                    tex: i32::from(p.tex),
                    emitter: i32::from(p.emitter),
                    age: i32::from(p.age),
                    life: i32::from(p.life),
                    hidden: (e.draw & 0x400) != 0 || (e.common & 2) != 0,
                });
            }
        }
        n
    }

    /// Computes a Mii-space effect attachment matrix (delegates to `mii_fx_place`).
    pub fn place(model: &MiiModel, pose: Option<&MiiPose>, head: bool) -> MiiResult<[[f32; 4]; 3]> {
        mii_fx_place(model, pose, head)
    }

    /// Computes a world-space effect attachment matrix (delegates to `mii_fx_place_in`).
    pub fn place_in(
        model: &MiiModel,
        pose: Option<&MiiPose>,
        head: bool,
        place: Option<&[[f32; 4]; 3]>,
    ) -> MiiResult<[[f32; 4]; 3]> {
        mii_fx_place_in(model, pose, head, place)
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn fx_ref(&self) -> Option<&MiiFx> {
        self.fx.as_deref()
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn ordered_particles_raw(&self) -> ([usize; MII_FX_PARTICLES], usize) {
        let mut idx = [0usize; MII_FX_PARTICLES];
        let n = self.ordered_indices(&mut idx);
        (idx, n)
    }

    #[cfg(target_arch = "powerpc")]
    pub(crate) fn particle_draw_info(&self, idx: usize) -> ParticleDrawInfo {
        let p = &self.ptcl[idx];
        ParticleDrawInfo {
            emitter: p.emitter as usize,
            texture: p.tex,
            pos: p.pos,
            vel: p.vel,
            size: p.size,
            scale: p.scale,
            rot_z: p.rot[2],
            color: p.color,
        }
    }

    fn resolve_handle(&self, h: i32) -> Option<usize> {
        if h <= 0 {
            return None;
        }
        let slot = (h & 0xFF) as usize;
        if slot >= MII_FX_INSTANCES {
            return None;
        }
        let inst = &self.inst[slot];
        if inst.emitter >= 0 && i32::from(inst.gen_id) == (h >> 8) {
            Some(slot)
        } else {
            None
        }
    }

    fn ordered_indices(&self, idx: &mut [usize; MII_FX_PARTICLES]) -> usize {
        let mut n = 0usize;
        for (i, p) in self.ptcl.iter().enumerate() {
            if p.emitter < 0 {
                continue;
            }
            let mut j = n;
            n += 1;
            while j > 0 && self.ptcl[idx[j - 1]].serial > p.serial {
                idx[j] = idx[j - 1];
                j -= 1;
            }
            idx[j] = i;
        }
        n
    }

    fn start_emitter(&mut self, emitter: usize, at: &[[f32; 4]; 3]) -> usize {
        let mut slot = 0usize;
        let mut found_free = false;
        for (i, inst) in self.inst.iter().enumerate() {
            if inst.emitter < 0 {
                slot = i;
                found_free = true;
                break;
            } else if inst.serial < self.inst[slot].serial {
                slot = i;
            }
        }
        if !found_free {
            self.replaced += 1;
        }
        self.gen_id = if self.gen_id >= 0x7FFF {
            1
        } else {
            self.gen_id + 1
        };
        self.serial += 1;
        let fx = self.fx.as_ref().expect("fx attached");
        let em_seed = fx.emitter[emitter].seed;
        let mut rng = if em_seed != 0 {
            em_seed
        } else {
            mix_u32(self.seed ^ mix_u32(self.serial))
        };
        if rng == 0 {
            rng = 1;
        }
        self.inst[slot] = MiiFxInst {
            emitter: emitter as i16,
            gen_id: self.gen_id,
            tick: 0,
            serial: self.serial,
            stepped: 0,
            rng,
            at: *at,
            accum: 0.0,
            emitted: false,
        };
        slot
    }

    fn alloc_particle(&self) -> usize {
        let mut slot = 0usize;
        for (i, p) in self.ptcl.iter().enumerate() {
            if p.emitter < 0 {
                return i;
            }
            if p.serial < self.ptcl[slot].serial {
                slot = i;
            }
        }
        slot
    }

    fn run_particle(&mut self, pi: usize, birth: bool) {
        let fx = self.fx.clone().expect("fx attached");
        let mut p = self.ptcl[pi];
        let e = &fx.emitter[p.emitter as usize];

        for i in 0..e.ntracks {
            let c = &fx.curve[e.track as usize + i];
            if c.kind == K_OFF || (i < e.ninit && !birth) {
                continue;
            }
            let seed = p.seed ^ mix_u32((i + 1) as u32);
            let f = curve_frame(c, i32::from(p.age), i32::from(p.life));
            match c.kind {
                K_COLOR0 | K_ALPHA0 | K_COLOR0S | K_ALPHA0S => {
                    if c.frames <= 1 && !birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    let target = usize::from(c.kind >> 1);
                    if (c.kind & 1) != 0 {
                        if (c.mask & 1) != 0 {
                            p.color[target][3] = clampf(v[0], 0.0, 255.0);
                        }
                    } else {
                        for (j, &vj) in v.iter().enumerate().take(3) {
                            if (c.mask >> j) & 1 != 0 {
                                p.color[target][j] = clampf(vj, 0.0, 255.0);
                            }
                        }
                    }
                }
                K_SIZE | K_SCALE => {
                    if c.frames <= 1 && !birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    for (j, &vj) in v.iter().enumerate().take(2) {
                        if (c.mask >> j) & 1 != 0 {
                            if c.kind == K_SCALE {
                                p.scale[j] = vj;
                            } else {
                                let factor = if e.size[j] != 0.0 {
                                    p.size[j] / e.size[j]
                                } else {
                                    1.0
                                };
                                p.size[j] = vj * factor;
                            }
                        }
                    }
                }
                K_ROTATE => {
                    if c.frames <= 1 && !birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    for (j, &vj) in v.iter().enumerate().take(3) {
                        if (c.mask >> j) & 1 != 0 {
                            p.rot[j] = vj;
                        }
                    }
                }
                K_TEXTURE => {
                    if c.nkeys > 0 {
                        let k = usize::from(fx.key[c.key as usize + key_at(&fx, c, f)].ref_idx);
                        if k < MII_FX_NAMES && c.ref_idx[k] >= 0 {
                            p.tex = c.ref_idx[k];
                        }
                    }
                }
                K_SPEED => {
                    if !birth && let Some(v) = curve_value(&fx, c, f, seed) {
                        for vj in &mut p.vel {
                            *vj *= v[0];
                        }
                    }
                }
                K_GRAVITY => {
                    if birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    let mut ax = c.dir;
                    if c.coord == 1 {
                        ax = xdir(&p.m, ax);
                    }
                    norm3(&mut ax);
                    let dst = if c.target == 1 {
                        &mut p.pos
                    } else {
                        &mut p.vel
                    };
                    for j in 0..3 {
                        dst[j] += ax[j] * v[0];
                    }
                }
                K_SPIN => {
                    if birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    let rm = rot_mtx([v[1], v[2], v[3]]);
                    let mut ax = [rm[0][1], rm[1][1], rm[2][1]];
                    if c.coord == 1 {
                        ax = xdir(&p.m, ax);
                    }
                    if norm3(&mut ax) <= 1e-12 {
                        continue;
                    }
                    if c.target == 1 {
                        let mut d = [
                            p.pos[0] - p.m[0][3],
                            p.pos[1] - p.m[1][3],
                            p.pos[2] - p.m[2][3],
                        ];
                        turn(&mut d, ax, v[0]);
                        for (j, &dj) in d.iter().enumerate() {
                            p.pos[j] = p.m[j][3] + dj;
                        }
                    } else {
                        turn(&mut p.vel, ax, v[0]);
                    }
                }
                K_VORTEX => {
                    if birth {
                        continue;
                    }
                    let Some(v) = curve_value(&fx, c, f, seed) else {
                        continue;
                    };
                    let mut ax = [v[3], v[4], v[5]];
                    if norm3(&mut ax) <= 1e-12 {
                        ax = [0.0, 1.0, 0.0];
                    }
                    if c.coord == 1 {
                        ax = xdir(&p.m, ax);
                    }
                    norm3(&mut ax);
                    let d = [
                        p.pos[0] - p.m[0][3],
                        p.pos[1] - p.m[1][3],
                        p.pos[2] - p.m[2][3],
                    ];
                    let mut t = [
                        ax[1] * d[2] - ax[2] * d[1],
                        ax[2] * d[0] - ax[0] * d[2],
                        ax[0] * d[1] - ax[1] * d[0],
                    ];
                    let r = norm3(&mut t);
                    if r <= 1e-6 {
                        continue;
                    }
                    let sp = if v[2] > 0.0 && r < v[2] {
                        v[0] + (v[1] - v[0]) * r / v[2]
                    } else {
                        v[1]
                    };
                    let dst = if c.target == 1 {
                        &mut p.pos
                    } else {
                        &mut p.vel
                    };
                    for j in 0..3 {
                        dst[j] += t[j] * sp;
                    }
                }
                _ => {}
            }
        }

        if !birth {
            for j in 0..3 {
                p.pos[j] += p.vel[j];
            }
        }
        self.ptcl[pi] = p;

        // Trigger child emitter keys crossed this frame.
        for i in 0..e.ntracks {
            let c = &fx.curve[e.track as usize + i];
            if c.kind != K_CHILD || (i < e.ninit && !birth) {
                continue;
            }
            let f = curve_frame(c, i32::from(p.age), i32::from(p.life));
            let prev = if birth || p.age == 0 {
                -1.0
            } else {
                curve_frame(c, i32::from(p.age) - 1, i32::from(p.life))
            };
            if prev == f {
                continue;
            }
            for k in 0..usize::from(c.nkeys) {
                let key = &fx.key[c.key as usize + k];
                let kf = f32::from(key.frame);
                let crossed = if prev < f {
                    kf > prev && kf <= f
                } else {
                    kf > prev || kf <= f
                };
                if !crossed
                    || key.child != 1
                    || usize::from(key.ref_idx) >= MII_FX_NAMES
                    || c.ref_idx[usize::from(key.ref_idx)] < 0
                {
                    continue;
                }
                let mut at = [[0.0f32; 4]; 3];
                for (j, row) in at.iter_mut().enumerate() {
                    row[..3].copy_from_slice(&p.at[j]);
                    row[3] = p.pos[j];
                }
                let child_em = c.ref_idx[usize::from(key.ref_idx)] as usize;
                self.start_emitter(child_em, &at);
            }
        }
    }

    fn spawn(&mut self, inst_idx: usize, m: &[[f32; 4]; 3], i: usize, n: usize, even: bool) {
        let fx = self.fx.clone().expect("fx attached");
        let em_idx = self.inst[inst_idx].emitter as usize;
        let e = &fx.emitter[em_idx];
        let mut rng = self.inst[inst_idx].rng;

        let pi = self.alloc_particle();
        self.serial += 1;
        let serial = self.serial;
        let pseed = rnd(&mut rng);

        let (pos, nrm) = emitter_form(e, &mut rng, i, n, even);

        let mut vel = [0.0f32; 3];
        let mut d = pos;
        if norm3(&mut d) <= 1e-12 {
            d = rnd_unit(&mut rng);
        }
        for j in 0..3 {
            vel[j] += d[j] * e.v_radial;
        }
        let mut y_d = [pos[0], 0.0, pos[2]];
        if norm3(&mut y_d) > 1e-12 {
            for j in 0..3 {
                vel[j] += y_d[j] * e.v_yaxis;
            }
        }
        if e.v_random != 0.0 {
            let rd = rnd_unit(&mut rng);
            for j in 0..3 {
                vel[j] += rd[j] * e.v_random;
            }
        }
        if e.v_normal != 0.0 {
            let nd = cone(nrm, e.v_normal_cone, &mut rng);
            for j in 0..3 {
                vel[j] += nd[j] * e.v_normal;
            }
        }
        if e.v_spec != 0.0 {
            let rm = rot_mtx(e.spec_dir);
            let y = [rm[0][1], rm[1][1], rm[2][1]];
            let sd = cone(y, e.v_spec_cone, &mut rng);
            for j in 0..3 {
                vel[j] += sd[j] * e.v_spec;
            }
        }
        let vf =
            1.0 - clampf(f32::from(e.vel_rnd), 0.0, 100.0) / 100.0 * (2.0 * rnd01(&mut rng) - 1.0);
        for vj in &mut vel {
            *vj *= vf;
        }

        let in_at = self.inst[inst_idx].at;
        let mut p_at = [[0.0f32; 3]; 3];
        for j in 0..3 {
            p_at[j].copy_from_slice(&in_at[j][..3]);
        }
        let unit: f32 = [0usize, 1, 2]
            .into_iter()
            .map(|j| {
                libm::sqrtf(
                    in_at[0][j] * in_at[0][j]
                        + in_at[1][j] * in_at[1][j]
                        + in_at[2][j] * in_at[2][j],
                ) / 3.0
            })
            .sum();
        let life = i32::from(e.ptcl_life)
            - (f32::from(e.ptcl_life) * rnd01(&mut rng) * clampf(f32::from(e.life_rnd), 0.0, 100.0)
                / 100.0) as i32;
        let sf =
            1.0 + clampf(f32::from(e.size_rnd), 0.0, 100.0) / 100.0 * (2.0 * rnd01(&mut rng) - 1.0);

        self.inst[inst_idx].rng = rng;

        let mut p = MiiFxPtcl {
            emitter: em_idx as i16,
            serial,
            seed: pseed,
            pos: xpoint(m, pos),
            vel: xdir(m, vel),
            m: *m,
            at: p_at,
            age: 0,
            life: life.max(1) as u16,
            size: [e.size[0] * sf * unit, e.size[1] * sf * unit],
            scale: e.pscale,
            rot: e.prot,
            color: [[0.0; 4]; 2],
            tex: e.tex as i16,
        };
        for j in 0..4 {
            p.color[0][j] = f32::from(e.color[0][j]);
            p.color[1][j] = f32::from(e.color[1][j]);
        }
        self.ptcl[pi] = p;
        self.run_particle(pi, true);
    }

    fn emit_instance(&mut self, inst_idx: usize) {
        let fx = self.fx.clone().expect("fx attached");
        let em_idx = self.inst[inst_idx].emitter as usize;
        let e = &fx.emitter[em_idx];

        let t = self.inst[inst_idx].tick;
        self.inst[inst_idx].tick += 1;
        let serial = self.inst[inst_idx].serial;
        let forever = (e.common & 4) != 0 || e.emit_life == 0xFFFF;
        let life = if forever {
            0xFFFF
        } else {
            i32::from(e.emit_life)
        };
        let even = (e.emit_flag & (1 << 17)) != 0;

        let mut sc = e.scale;
        let mut ro = e.rot;
        let mut tr = e.trans;
        let mut count = e.emit;

        for i in 0..e.nemit_tracks {
            let c = &fx.curve[e.track as usize + e.ntracks + i];
            if c.kind == K_OFF {
                continue;
            }
            let age = t.min(0xFFFF) as i32;
            let Some(v) = curve_value(&fx, c, curve_frame(c, age, life), self.inst[inst_idx].rng)
            else {
                continue;
            };
            if c.kind == K_EMIT_EMISSION {
                count = v[0];
            } else {
                let to = match c.kind {
                    K_EMIT_SCALE => Some(&mut sc),
                    K_EMIT_ROTATE => Some(&mut ro),
                    K_EMIT_TRANSLATE => Some(&mut tr),
                    _ => None,
                };
                if let Some(dst) = to {
                    for j in 0..3 {
                        if (c.mask >> j) & 1 != 0 {
                            dst[j] = v[j];
                        }
                    }
                }
            }
        }

        let m = place_mtx(&self.inst[inst_idx].at, sc, ro, tr);
        let at_tick = t >= u32::from(e.start)
            && (forever || t - u32::from(e.start) < u32::from(e.emit_life))
            && (t - u32::from(e.start)).is_multiple_of(u32::from(e.interval) + 1);

        if at_tick {
            let n = if even {
                usize::from(e.div)
            } else {
                let mut rng = self.inst[inst_idx].rng;
                let rf = 1.0
                    + clampf(f32::from(e.emit_rnd), 0.0, 100.0) / 100.0
                        * (2.0 * rnd01(&mut rng) - 1.0);
                self.inst[inst_idx].rng = rng;
                let scaled = count * rf;
                self.inst[inst_idx].accum += clampf(scaled, 0.0, MII_FX_PARTICLES as f32);
                let mut n = self.inst[inst_idx].accum as usize;
                self.inst[inst_idx].accum -= n as f32;
                if !self.inst[inst_idx].emitted && n == 0 && scaled > 0.0 {
                    n = 1;
                    self.inst[inst_idx].accum = 0.0;
                }
                n
            }
            .min(MII_FX_PARTICLES);

            for i in 0..n {
                if self.inst[inst_idx].serial != serial {
                    return;
                }
                self.spawn(inst_idx, &m, i, n, even);
            }
            if self.inst[inst_idx].serial != serial {
                return;
            }
            if n > 0 {
                self.inst[inst_idx].emitted = true;
            }
        }

        if !forever && t + 1 >= u32::from(e.start) + u32::from(e.emit_life) {
            self.inst[inst_idx].emitter = -1;
        }
    }

    fn step_one(&mut self) {
        self.frame += 1;
        for i in 0..MII_FX_PARTICLES {
            if self.ptcl[i].emitter < 0 {
                continue;
            }
            self.ptcl[i].age += 1;
            if self.ptcl[i].age >= self.ptcl[i].life {
                self.ptcl[i].emitter = -1;
                continue;
            }
            self.run_particle(i, false);
        }

        let mut rounds = 0usize;
        let mut more = true;
        while more && rounds < 4 * MII_FX_INSTANCES {
            more = false;
            for i in 0..MII_FX_INSTANCES {
                if rounds >= 4 * MII_FX_INSTANCES {
                    break;
                }
                if self.inst[i].emitter < 0 || self.inst[i].stepped == self.frame {
                    continue;
                }
                self.inst[i].stepped = self.frame;
                self.emit_instance(i);
                more = true;
                rounds += 1;
            }
        }
    }
}

fn emitter_form(
    e: &MiiFxEmitter,
    r: &mut u32,
    i: usize,
    n: usize,
    even: bool,
) -> ([f32; 3], [f32; 3]) {
    let kind = e.emit_flag & 0xFF;
    let mut pos = [0.0f32; 3];
    let mut nrm = [0.0f32, 1.0, 0.0];
    if kind != 0 && kind != 7 {
        return (pos, nrm);
    }
    let rx = e.param[0];
    let rz = if (e.emit_flag & (1 << 25)) != 0 {
        rx
    } else if kind == 7 {
        e.param[5]
    } else if e.param[4] != 0.0 {
        e.param[4]
    } else {
        rx
    };
    let inner = clampf(e.param[1] / 100.0, 0.0, 1.0);
    let a0 = e.param[2];
    let span = e.param[3] - e.param[2];
    let a = if even {
        let jitter = if (e.emit_flag & (1 << 18)) != 0 {
            0.0
        } else {
            rnd01(r)
        };
        a0 + span * ((i as f32) + jitter) / (n.max(1) as f32)
    } else {
        a0 + span * rnd01(r)
    };
    let mut t = rnd01(r);
    t = if (e.emit_flag & (1 << 24)) != 0 {
        libm::sqrtf(inner * inner + (1.0 - inner * inner) * t)
    } else {
        inner + (1.0 - inner) * t
    };
    pos[0] = rx * t * libm::cosf(a);
    pos[2] = rz * t * libm::sinf(a);
    if kind == 7 {
        pos[1] = (rnd01(r) - 0.5) * e.param[4];
        nrm = [libm::cosf(a), 0.0, libm::sinf(a)];
    }
    (pos, nrm)
}
