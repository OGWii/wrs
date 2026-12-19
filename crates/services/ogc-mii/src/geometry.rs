//! Mii geometry: RFL shape decoding, fallback body, mesh packing, triangle
//! stripping, and head LOD decimation.
//!
//! Port of HBC Reborn's `sdk/mii/miidraw.c` geometry pipeline.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::f32::consts::PI;

use crate::error::{MiiError, MiiResult};
use crate::face::{FAV_COLORS, SKIN_COLORS, pick, rgba_u32};
use crate::record::{MII_FEMALE, MII_ID_NORMAL, MII_ID_SIZE, Mii};
use crate::resource::{AlignedBuf, MiiResource, be16, bef32, bes16};

pub const MII_HEAD_LODS: usize = 4;

/// Half-pixel error tolerances for head LODs (levels 1..=4).
pub const HEAD_TOL: [f32; MII_HEAD_LODS] = [0.57, 0.94, 1.7, 3.4];

pub use crate::record::{
    mii_id_empty as id_empty, mii_id_flags as id_flags, mii_unpack as unpack_raw_mii,
};

/// Returns `true` when `id` belongs to a special (gold-trouser) Mii.
#[inline]
pub fn is_special_id(id: &[u8; MII_ID_SIZE]) -> bool {
    !id_empty(id) && (id_flags(id) & MII_ID_NORMAL) == 0
}

/// Shared backing entry for a deduplicated `MiiMesh`.
#[derive(Debug)]
pub(crate) struct SharedMeshData {
    pub(crate) hash: u32,
    pub(crate) whole: u32,
    pub(crate) count: usize,
    pub(crate) lods: usize,
    pub(crate) lod_count: [usize; MII_HEAD_LODS],
    pub(crate) lod_first: [u32; MII_HEAD_LODS],
    pub(crate) lod_at: [u32; MII_HEAD_LODS],
    pub(crate) lod_size: [u32; MII_HEAD_LODS],
    pub(crate) pack: AlignedBuf,
    #[cfg(not(target_arch = "powerpc"))]
    pub(crate) idx: Vec<u16>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) dl: AlignedBuf,
}

impl SharedMeshData {
    pub(crate) fn byte_len(&self) -> u32 {
        #[cfg(not(target_arch = "powerpc"))]
        {
            self.pack.len() as u32 + (self.idx.len() * 2) as u32
        }
        #[cfg(target_arch = "powerpc")]
        {
            self.pack.len() as u32 + self.dl.len() as u32
        }
    }
}

/// One packed Mii mesh part (head part or procedural body part).
#[derive(Clone, Debug)]
pub struct MiiMesh {
    pub count: usize,
    pub v: Vec<f32>,
    pub color: u32,
    pub tex: i32,
    pub flip: bool,
    pub nverts: usize,
    pub pos_frac: i32,
    pub st_frac: i32,
    pub(crate) pack: Option<AlignedBuf>,
    pub pack_nrm: u32,
    pub pack_st: u32,
    pub idx: Vec<u16>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) dl: Option<AlignedBuf>,
    pub dl_size: u32,
    pub lods: usize,
    pub lod_count: [usize; MII_HEAD_LODS],
    pub lod_first: [u32; MII_HEAD_LODS],
    pub lod_at: [u32; MII_HEAD_LODS],
    pub lod_size: [u32; MII_HEAD_LODS],
    pub(crate) shared: Option<Arc<SharedMeshData>>,
    pub whole: u32,
}

impl Default for MiiMesh {
    fn default() -> Self {
        Self {
            count: 0,
            v: Vec::new(),
            color: 0,
            tex: -1,
            flip: false,
            nverts: 0,
            pos_frac: 0,
            st_frac: 0,
            pack: None,
            pack_nrm: 0,
            pack_st: 0,
            idx: Vec::new(),
            #[cfg(target_arch = "powerpc")]
            dl: None,
            dl_size: 0,
            lods: 0,
            lod_count: [0; MII_HEAD_LODS],
            lod_first: [0; MII_HEAD_LODS],
            lod_at: [0; MII_HEAD_LODS],
            lod_size: [0; MII_HEAD_LODS],
            shared: None,
            whole: 0,
        }
    }
}

impl MiiMesh {
    /// Frees all vertex, index, packed, and display-list data, leaving an empty mesh.
    pub fn free(&mut self) {
        *self = Self::default();
    }

    /// Returns the packed vertex buffer (positions, normals, UVs), whether owned or shared.
    pub fn pack_bytes(&self) -> &[u8] {
        if let Some(shared) = &self.shared {
            return &shared.pack;
        }
        self.pack.as_deref().unwrap_or(&[])
    }

    /// Returns the byte length of the packed vertex buffer.
    pub fn pack_byte_len(&self) -> u32 {
        self.pack_st + (((self.nverts as u32) * 4 + 31) & !31)
    }

    /// Returns the corner indices (owned or shared on host).
    pub fn indices(&self) -> &[u16] {
        #[cfg(not(target_arch = "powerpc"))]
        if let Some(shared) = &self.shared {
            return &shared.idx;
        }
        &self.idx
    }

    /// Returns the triangle corner indices for LOD `lod` (`0` = full resolution).
    pub fn lod_indices(&self, lod: usize) -> &[u16] {
        let all = self.indices();
        if lod > 0 && self.lods > 0 {
            let l = lod.min(self.lods) - 1;
            let start = self.lod_first[l] as usize;
            let end = start + self.lod_count[l];
            all.get(start..end).unwrap_or(&[])
        } else {
            all.get(..self.count).unwrap_or(&[])
        }
    }

    /// Returns the GX display list slice for LOD `lod` (`0` = full resolution) on PowerPC.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn display_list(&self, lod: usize) -> Option<&[u8]> {
        let full = if let Some(shared) = &self.shared {
            &shared.dl[..]
        } else {
            self.dl.as_deref()?
        };
        if lod > 0 && self.lods > 0 {
            let l = lod.min(self.lods) - 1;
            let start = self.lod_at[l] as usize;
            let size = self.lod_size[l] as usize;
            full.get(start..start + size)
        } else {
            let size = if self.lods > 0 {
                self.lod_at[0] as usize
            } else {
                self.dl_size as usize
            };
            full.get(..size)
        }
    }

    /// Builds 32-byte aligned GX display lists for full and LOD levels on PowerPC.
    #[cfg(target_arch = "powerpc")]
    pub(crate) fn build_display_lists(&mut self) -> MiiResult<()> {
        if self.count == 0 || self.shared.is_some() {
            return Ok(());
        }
        let w = if self.nverts < 256 { 1 } else { 2 };
        let mut parts: Vec<Vec<u8>> = Vec::with_capacity(self.lods + 1);
        for l in 0..=self.lods {
            let slice = if l == 0 {
                &self.idx[..self.count]
            } else {
                let first = self.lod_first[l - 1] as usize;
                &self.idx[first..first + self.lod_count[l - 1]]
            };
            parts.push(list_bytes(slice, w)?);
        }
        let mut total = 0u32;
        for (l, p) in parts.iter().enumerate() {
            if l > 0 {
                self.lod_at[l - 1] = total;
                self.lod_size[l - 1] = p.len() as u32;
            }
            total += p.len() as u32;
        }
        let mut dl = AlignedBuf::new_zeroed(total as usize)?;
        let mut at = 0usize;
        for p in &parts {
            dl[at..at + p.len()].copy_from_slice(p);
            at += p.len();
        }
        dl.dc_flush();
        if let Some(pack) = &self.pack {
            pack.dc_flush();
        }
        self.dl = Some(dl);
        self.dl_size = total;
        self.v.clear();
        self.v.shrink_to_fit();
        self.idx.clear();
        self.idx.shrink_to_fit();
        Ok(())
    }
}

/// Returns `true` if `(a, b, c)` is a cyclic rotation of triangle `t`.
#[inline]
fn same_turn(t: &[u16], a: u16, b: u16, c: u16) -> bool {
    (t[0] == a && t[1] == b && t[2] == c)
        || (t[1] == a && t[2] == b && t[0] == c)
        || (t[2] == a && t[0] == b && t[1] == c)
}

fn scratch<T: Copy>(len: usize, value: T) -> MiiResult<Vec<T>> {
    let mut data = Vec::new();
    data.try_reserve_exact(len).map_err(|_| MiiError::Mem)?;
    data.resize(len, value);
    Ok(data)
}

/// Converts `ntri` triangle index triples into greedy triangle strips.
///
/// `out` must have room for at least `3 * ntri` entries and `lens` for at least `ntri`.
/// Returns the number of strips written. Each strip has at most `65535` vertices.
pub fn mii_strips(tri: &[u16], ntri: usize, out: &mut [u16], lens: &mut [u16]) -> MiiResult<usize> {
    let corners = ntri.checked_mul(3).ok_or(MiiError::Arg)?;
    // Linked lists of triangle corners use signed 32-bit indices.
    if corners > i32::MAX as usize
        || tri.len() < corners
        || out.len() < corners
        || lens.len() < ntri
    {
        return Err(MiiError::Arg);
    }
    if ntri == 0 {
        return Ok(0);
    }
    let mut nv = 0usize;
    for &idx in &tri[..corners] {
        if usize::from(idx) >= nv {
            nv = usize::from(idx) + 1;
        }
    }

    let mut used = scratch(ntri, 0u8)?;
    let mut first = scratch(nv.max(1), -1i32)?;
    let mut next = scratch(corners, -1i32)?;
    for i in 0..corners {
        let v = usize::from(tri[i]);
        next[i] = first[v];
        first[v] = i as i32;
    }

    let mut nstrips = 0usize;
    let mut at = 0usize;
    let mut left = ntri;

    while left > 0 {
        let mut start = 0usize;
        let mut fewest = 4usize;

        for i in 0..ntri {
            if fewest == 0 {
                break;
            }
            if used[i] != 0 {
                continue;
            }
            let mut n = 0usize;
            for e in 0..3 {
                let u = tri[3 * i + e];
                let v = tri[3 * i + (e + 1) % 3];
                let mut c = first[usize::from(u)];
                while c >= 0 {
                    let o = (c as usize) / 3;
                    if o != i
                        && used[o] == 0
                        && (tri[3 * o] == v || tri[3 * o + 1] == v || tri[3 * o + 2] == v)
                    {
                        n += 1;
                        break;
                    }
                    c = next[c as usize];
                }
            }
            if n < fewest {
                fewest = n;
                start = i;
            }
        }

        used[start] = 1;
        left -= 1;
        out[at] = tri[3 * start];
        out[at + 1] = tri[3 * start + 1];
        out[at + 2] = tri[3 * start + 2];
        let mut len = 3usize;

        loop {
            let a = out[at + len - 2];
            let b = out[at + len - 1];
            let mut found: i32 = -1;
            let mut x = 0u16;
            let mut c = first[usize::from(a)];
            while c >= 0 && found < 0 {
                let o = (c as usize) / 3;
                if used[o] == 0 {
                    let t = &tri[3 * o..3 * o + 3];
                    let mut third = None;
                    for &tv in t {
                        if tv != a && tv != b {
                            third = Some(tv);
                            break;
                        }
                    }
                    if let Some(th) = third
                        && (t[0] == b || t[1] == b || t[2] == b)
                    {
                        let matches = if (len - 2).is_multiple_of(2) {
                            same_turn(t, a, b, th)
                        } else {
                            same_turn(t, b, a, th)
                        };
                        if matches {
                            found = o as i32;
                            x = th;
                        }
                    }
                }
                c = next[c as usize];
            }
            if found < 0 || len == 0xFFFF {
                break;
            }
            used[found as usize] = 1;
            left -= 1;
            out[at + len] = x;
            len += 1;
        }
        lens[nstrips] = len as u16;
        nstrips += 1;
        at += len;
    }

    Ok(nstrips)
}

/// Encodes `idx` into GX triangle strip display list bytes (`GX_TRIANGLESTRIP | GX_VTXFMT0`),
/// padded with `0` (`GX_NOP`) to a 32-byte multiple.
#[cfg(target_arch = "powerpc")]
pub(crate) fn list_bytes(idx: &[u16], w: usize) -> MiiResult<Vec<u8>> {
    let n = idx.len() / 3;
    let mut v = scratch(3 * (n + 1), 0u16)?;
    let mut lens = scratch(n + 1, 0u16)?;
    let ns = mii_strips(idx, n, &mut v, &mut lens)?;
    let mut need = 0usize;
    for &l in &lens[..ns] {
        need += 3 + usize::from(l) * 3 * w;
    }
    let padded = ((need + 31) & !31).max(32);
    let mut out = Vec::new();
    out.try_reserve_exact(padded).map_err(|_| MiiError::Mem)?;
    out.resize(padded, 0);

    let mut at = 0usize;
    let mut p = 0usize;
    for &len in &lens[..ns] {
        out[p] = 0x98; // GX_TRIANGLESTRIP | GX_VTXFMT0
        out[p + 1] = (len >> 8) as u8;
        out[p + 2] = len as u8;
        p += 3;
        for _ in 0..usize::from(len) {
            let vi = v[at];
            for _ in 0..3 {
                if w == 2 {
                    out[p] = (vi >> 8) as u8;
                    out[p + 1] = vi as u8;
                    p += 2;
                } else {
                    out[p] = vi as u8;
                    p += 1;
                }
            }
            at += 1;
        }
    }
    Ok(out)
}

pub(crate) struct ShapeFormat<'a> {
    pub(crate) tag: &'a [u8; 4],
    pub(crate) texcoords: bool,
}

pub(crate) struct ShapePlacement {
    pub(crate) scale: f32,
    pub(crate) at: [f32; 3],
    pub(crate) flip: bool,
}

/// Decodes one RFL shape resource into an un-packed triangle-list `MiiMesh`.
pub(crate) fn load_shape(
    res: &MiiResource,
    arc: usize,
    idx: usize,
    format: ShapeFormat<'_>,
    placement: ShapePlacement,
    anchors: Option<&mut [[f32; 3]; 3]>,
) -> MiiResult<MiiMesh> {
    let ShapeFormat { tag, texcoords } = format;
    let ShapePlacement { scale, at, flip } = placement;
    let f = res.file(arc, idx)?;
    if f.len() < 6 || &f[..4] != tag {
        return Err(MiiError::Format);
    }
    let mut cur = 4usize;
    if let Some(anc) = anchors {
        if f.len() - cur < 36 {
            return Err(MiiError::Format);
        }
        for (i, slot) in anc.iter_mut().enumerate() {
            slot[0] = bef32(f, cur + 12 * i)?;
            slot[1] = bef32(f, cur + 12 * i + 4)?;
            slot[2] = bef32(f, cur + 12 * i + 8)?;
        }
        cur += 36;
    }

    let npos = usize::from(be16(f, cur)?);
    cur += 2;
    if npos == 0 {
        return Ok(MiiMesh::default());
    }
    let pos_at = cur;
    cur = cur.checked_add(6 * npos).ok_or(MiiError::Format)?;

    let nnrm = usize::from(be16(f, cur)?);
    cur += 2;
    let nrm_at = cur;
    cur = cur.checked_add(6 * nnrm).ok_or(MiiError::Format)?;

    let mut ntxc = 0usize;
    let mut txc_at = 0usize;
    if texcoords {
        ntxc = usize::from(be16(f, cur)?);
        cur += 2;
        txc_at = cur;
        cur = cur.checked_add(4 * ntxc).ok_or(MiiError::Format)?;
    }

    if cur >= f.len() {
        return Err(MiiError::Format);
    }
    let nprim = usize::from(f[cur]);
    cur += 1;
    let prims_at = cur;
    let per = if texcoords { 3usize } else { 2usize };

    // First pass: validate bounds and count output triangle vertices.
    let mut total = 0usize;
    for _ in 0..nprim {
        if f.len() - cur < 2 {
            return Err(MiiError::Format);
        }
        let n = usize::from(f[cur]);
        let kind = f[cur + 1];
        cur += 2;
        let bytes = n.checked_mul(per).ok_or(MiiError::Format)?;
        if f.len() - cur < bytes {
            return Err(MiiError::Format);
        }
        for j in 0..n {
            let e = &f[cur + per * j..];
            if usize::from(e[0]) >= npos
                || usize::from(e[1]) >= nnrm
                || (texcoords && usize::from(e[2]) >= ntxc)
            {
                return Err(MiiError::Format);
            }
        }
        cur += bytes;
        if n < 3 {
            continue;
        }
        match kind {
            0x80 => total += (n / 4) * 6,
            0x90 => total += (n / 3) * 3,
            0x98 | 0xA0 => total += (n - 2) * 3,
            _ => return Err(MiiError::Format),
        }
    }

    let mut v = Vec::new();
    v.try_reserve_exact(8 * total.max(1))
        .map_err(|_| MiiError::Mem)?;
    cur = prims_at;
    for _ in 0..nprim {
        let n = usize::from(f[cur]);
        let kind = f[cur + 1];
        let vx = &f[cur + 2..];
        cur += 2 + n * per;
        if n < 3 {
            continue;
        }
        let tris = match kind {
            0x80 => (n / 4) * 2,
            0x90 => n / 3,
            0x98 | 0xA0 => n - 2,
            _ => 0,
        };
        for t in 0..tris {
            let mut tri = match kind {
                0x80 => [
                    (t / 2) * 4,
                    (t / 2) * 4 + if t % 2 != 0 { 2 } else { 1 },
                    (t / 2) * 4 + if t % 2 != 0 { 3 } else { 2 },
                ],
                0x90 => [3 * t, 3 * t + 1, 3 * t + 2],
                0x98 => [
                    if t % 2 != 0 { t + 1 } else { t },
                    if t % 2 != 0 { t } else { t + 1 },
                    t + 2,
                ],
                _ => [0, t + 1, t + 2],
            };
            if flip {
                tri.swap(1, 2);
            }
            for &corner in &tri {
                let e = &vx[per * corner..];
                let pp = pos_at + 6 * usize::from(e[0]);
                let nn = nrm_at + 6 * usize::from(e[1]);
                let x = f32::from(bes16(f, pp)?) / 256.0;
                let y = f32::from(bes16(f, pp + 2)?) / 256.0;
                let z = f32::from(bes16(f, pp + 4)?) / 256.0;
                let nx = f32::from(bes16(f, nn)?) / 16384.0;
                let ny = f32::from(bes16(f, nn + 2)?) / 16384.0;
                let nz = f32::from(bes16(f, nn + 4)?) / 16384.0;
                v.push(at[0] + (if flip { -x } else { x }) * scale);
                v.push(at[1] + y * scale);
                v.push(at[2] + z * scale);
                v.push(if flip { -nx } else { nx });
                v.push(ny);
                v.push(nz);
                if texcoords {
                    let tt = txc_at + 4 * usize::from(e[2]);
                    v.push(f32::from(bes16(f, tt)?) / 8192.0);
                    v.push(f32::from(bes16(f, tt + 2)?) / 8192.0);
                } else {
                    v.push(0.0);
                    v.push(0.0);
                }
            }
        }
    }

    Ok(MiiMesh {
        count: v.len() / 8,
        v,
        tex: -1,
        ..MiiMesh::default()
    })
}

fn lathe(prof: &[[f32; 2]], seg: usize, zscale: f32, color: u32) -> MiiResult<MiiMesh> {
    let n = prof.len();
    let count = 6 * seg * (n - 1);
    let mut v = Vec::new();
    v.try_reserve_exact(8 * count).map_err(|_| MiiError::Mem)?;

    const QUAD: [[usize; 2]; 6] = [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]];
    for i in 0..n - 1 {
        for j in 0..seg {
            for q in QUAD {
                let ring = i + q[1];
                let s = j + q[0];
                let th = 2.0 * PI * (s as f32) / (seg as f32);
                let ct = libm::cosf(th);
                let st = libm::sinf(th);
                let lo = if ring > 0 { ring - 1 } else { ring };
                let hi = if ring + 1 < n { ring + 1 } else { ring };
                let dy = prof[hi][0] - prof[lo][0];
                let dr = prof[hi][1] - prof[lo][1];
                let nr = dy;
                let ny = -dr;
                let nx = nr * ct;
                let nz = nr * st / zscale;
                let mut l = libm::sqrtf(nx * nx + ny * ny + nz * nz);
                if l < 1e-6 {
                    l = 1.0;
                }
                v.push(prof[ring][1] * ct);
                v.push(prof[ring][0]);
                v.push(prof[ring][1] * st * zscale);
                v.push(nx / l);
                v.push(ny / l);
                v.push(nz / l);
                v.push(0.0);
                v.push(0.0);
            }
        }
    }

    Ok(MiiMesh {
        count,
        v,
        color,
        tex: -1,
        ..MiiMesh::default()
    })
}

fn ellipse_profile(n: usize, y0: f32, ry: f32, rx: f32) -> Vec<[f32; 2]> {
    let mut prof = Vec::with_capacity(n);
    for i in 0..n {
        let a = PI * (-0.5 + (i as f32) / ((n - 1) as f32));
        prof.push([y0 + ry * libm::sinf(a), rx * libm::cosf(a)]);
    }
    prof
}

pub(crate) struct FallbackBodyOut {
    pub parts: [MiiMesh; 7],
    pub body_scale: [f32; 2],
    pub head_y: f32,
    pub shoulder: [f32; 3],
    pub hip: [f32; 3],
    pub arm_len: f32,
    pub shoe: [f32; 2],
    pub shirt: u32,
    pub pants: u32,
}

/// Generates the procedural fallback body meshes and proportions matching `miidraw.c`.
pub(crate) fn make_fallback_body(m: &Mii) -> MiiResult<FallbackBodyOut> {
    const BODY_WAIST_Y: f32 = 94.0;
    const BODY_WAIST_R: f32 = 18.5;
    const BODY_TORSO_TOP: f32 = 158.0;
    const BODY_CROTCH_Y: f32 = 80.0;
    const BODY_LEG_X: f32 = 9.6;
    const BODY_ARM_Y: f32 = 150.0;
    const BODY_ARM_LEN: f32 = 72.0;

    let female = m.sex == MII_FEMALE;
    let shirt = rgba_u32(FAV_COLORS[pick(usize::from(m.fav_color), 12)]);
    let skin = rgba_u32(SKIN_COLORS[pick(usize::from(m.face_color), 6)]);
    let pants = if is_special_id(&m.id) {
        0xC09838FF
    } else {
        0x5C5C66FF
    };
    let shoe_col = 0x34343AFF;

    let h = f32::from(m.height);
    let b = f32::from(m.build);
    let sx = (b * (h * 0.47 / 128.0 + 0.4)) / 128.0 + h * 0.23 / 128.0 + 0.4;
    let sy = h * 0.77 / 128.0 + 0.5;
    let body_scale = [libm::powf(sx / 0.8325, 0.6), sy / 0.885];

    let sh = if female { 18.2 } else { 20.0 };
    let leg_r = if female { 6.4 } else { 7.0 };
    let arm_r = if female { 3.9 } else { 4.3 };

    let torso = lathe(
        &[
            [BODY_WAIST_Y - 2.0, 0.0],
            [BODY_WAIST_Y - 2.0, BODY_WAIST_R],
            [110.0, BODY_WAIST_R + 0.3],
            [128.0, (BODY_WAIST_R + sh) / 2.0 + 0.3],
            [146.0, sh],
            [152.0, sh - 0.6],
            [155.5, sh - 2.6],
            [157.5, sh - 7.0],
            [BODY_TORSO_TOP, 0.0],
        ],
        22,
        0.66,
        shirt,
    )?;

    let hips = lathe(
        &[
            [BODY_CROTCH_Y - 4.0, 0.0],
            [BODY_CROTCH_Y - 4.0, BODY_LEG_X + leg_r - 1.5],
            [BODY_CROTCH_Y, BODY_LEG_X + leg_r - 0.4],
            [BODY_CROTCH_Y + 6.0, BODY_WAIST_R - 0.6],
            [BODY_WAIST_Y, BODY_WAIST_R],
            [BODY_WAIST_Y + 1.0, BODY_WAIST_R - 0.2],
            [BODY_WAIST_Y + 1.2, 0.0],
        ],
        22,
        0.66,
        pants,
    )?;

    let leg = lathe(
        &[
            [-BODY_CROTCH_Y + 3.0, 0.0],
            [-BODY_CROTCH_Y + 3.0, leg_r - 0.6],
            [-BODY_CROTCH_Y + 6.0, leg_r],
            [-2.0, leg_r + 0.2],
            [2.0, 0.0],
        ],
        14,
        0.95,
        pants,
    )?;

    let shoe_prof = ellipse_profile(8, 0.0, 3.4, leg_r);
    let shoe_mesh = lathe(&shoe_prof, 14, 1.45, shoe_col)?;

    let arm = lathe(
        &[
            [-BODY_ARM_LEN, 0.0],
            [-BODY_ARM_LEN, arm_r - 0.6],
            [-BODY_ARM_LEN + 2.0, arm_r - 0.3],
            [-20.0, arm_r],
            [-3.0, arm_r + 0.4],
            [1.5, arm_r],
            [4.0, 0.0],
        ],
        14,
        1.0,
        shirt,
    )?;

    let hand_prof = ellipse_profile(9, 0.0, arm_r + 1.8, arm_r + 1.8);
    let hand = lathe(&hand_prof, 14, 0.9, skin)?;

    let neck = lathe(&[[0.0, 6.0], [14.0, 5.6]], 12, 1.0, skin)?;

    Ok(FallbackBodyOut {
        parts: [torso, hips, leg, shoe_mesh, arm, hand, neck],
        body_scale,
        head_y: (BODY_TORSO_TOP + 2.0) * body_scale[1],
        shoulder: [
            (sh + arm_r + 0.8) * body_scale[0],
            BODY_ARM_Y * body_scale[1],
            0.0,
        ],
        hip: [
            BODY_LEG_X * body_scale[0],
            BODY_CROTCH_Y * body_scale[1],
            0.0,
        ],
        arm_len: BODY_ARM_LEN,
        shoe: [3.0, 2.5],
        shirt,
        pants,
    })
}

fn frac_for(most: f32) -> i32 {
    let mut f = 14;
    while f > 0 && most * ((1u32 << f) as f32) > 32767.0 {
        f -= 1;
    }
    f
}

#[inline]
fn fixed16(v: f32, frac: i32) -> i16 {
    let q = v * ((1u32 << frac) as f32);
    if q > 32767.0 {
        32767
    } else if q < -32768.0 {
        -32768
    } else if q < 0.0 {
        (q - 0.5) as i16
    } else {
        (q + 0.5) as i16
    }
}

/// Deduplicates vertices and packs positions (`i16`), normals (`i8`), and UVs (`i16`)
/// into a 32-byte aligned buffer matching `miidraw.c`.
pub(crate) fn pack_mesh(mesh: &mut MiiMesh) -> MiiResult<()> {
    let n = mesh.count;
    if n == 0 {
        return Ok(());
    }
    let mut cap = 64usize;
    while cap < 2 * n {
        cap *= 2;
    }
    let mut slot = scratch(cap, -1i32)?;
    let mut first = Vec::new();
    first.try_reserve_exact(n).map_err(|_| MiiError::Mem)?;
    let mut idx = Vec::new();
    idx.try_reserve_exact(n).map_err(|_| MiiError::Mem)?;

    let mut nv = 0usize;
    for i in 0..n {
        let base = 8 * i;
        let mut h = 2166136261u32;
        for &fv in &mesh.v[base..base + 8] {
            for b in fv.to_ne_bytes() {
                h = (h ^ u32::from(b)).wrapping_mul(16777619u32);
            }
        }
        let mut s = (h as usize) & (cap - 1);
        while slot[s] >= 0 {
            let fi = (first[slot[s] as usize] as usize) * 8;
            if (0usize..8).all(|k| mesh.v[fi + k].to_bits() == mesh.v[base + k].to_bits()) {
                break;
            }
            s = (s + 1) & (cap - 1);
        }
        if slot[s] < 0 {
            if nv >= 65535 {
                return Err(MiiError::Format);
            }
            slot[s] = nv as i32;
            first.push(i);
            nv += 1;
        }
        idx.push(slot[s] as u16);
    }

    let mut pmost = 0.0f32;
    let mut smost = 0.0f32;
    for &fi in &first {
        let v = &mesh.v[8 * fi..8 * fi + 8];
        for &p in &v[..3] {
            pmost = pmost.max(libm::fabsf(p));
        }
        for &uv in &v[6..8] {
            smost = smost.max(libm::fabsf(uv));
        }
    }

    mesh.pos_frac = frac_for(pmost);
    mesh.st_frac = frac_for(smost);
    mesh.pack_nrm = ((nv as u32) * 6 + 31) & !31;
    mesh.pack_st = mesh.pack_nrm + (((nv as u32) * 3 + 31) & !31);
    let total_bytes = (mesh.pack_st + (((nv as u32) * 4 + 31) & !31)) as usize;

    let mut pack = AlignedBuf::new_zeroed(total_bytes)?;
    let nrm_off = mesh.pack_nrm as usize;
    let st_off = mesh.pack_st as usize;

    for (i, &fi) in first.iter().enumerate() {
        let v = &mesh.v[8 * fi..8 * fi + 8];
        for k in 0..3 {
            let p_bytes = fixed16(v[k], mesh.pos_frac).to_ne_bytes();
            let p_at = (3 * i + k) * 2;
            pack[p_at..p_at + 2].copy_from_slice(&p_bytes);

            let c = v[3 + k] * 64.0;
            let n_val = if c > 127.0 {
                127i8
            } else if c < -128.0 {
                -128i8
            } else if c < 0.0 {
                (c - 0.5) as i8
            } else {
                (c + 0.5) as i8
            };
            pack[nrm_off + 3 * i + k] = n_val as u8;
        }
        for k in 0..2 {
            let st_bytes = fixed16(v[6 + k], mesh.st_frac).to_ne_bytes();
            let s_at = st_off + (2 * i + k) * 2;
            pack[s_at..s_at + 2].copy_from_slice(&st_bytes);
        }
    }

    mesh.idx = idx;
    mesh.pack = Some(pack);
    mesh.nverts = nv;
    Ok(())
}

fn quad_add_plane(q: &mut [f64], n: [f64; 3], d: f64, w: f64) {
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

fn quad_sum_at(a: &[f64], b: &[f64], p: &[f32]) -> f64 {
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

fn cross3(a: &[f32], b: &[f32], c: &[f32]) -> [f64; 3] {
    let u = [
        f64::from(b[0] - a[0]),
        f64::from(b[1] - a[1]),
        f64::from(b[2] - a[2]),
    ];
    let v = [
        f64::from(c[0] - a[0]),
        f64::from(c[1] - a[1]),
        f64::from(c[2] - a[2]),
    ];
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

struct TexShiftMesh<'a> {
    t: &'a [usize],
    dead: &'a [u8],
    node: &'a [usize],
    pos: &'a [f32],
    uv: &'a [f32],
    vfirst: &'a [usize],
    vlist: &'a [usize],
    cfirst: &'a [usize],
    clist: &'a [usize],
}

fn tex_shift(mesh: TexShiftMesh<'_>, u: usize, v: usize) -> f64 {
    let TexShiftMesh {
        t,
        dead,
        node,
        pos,
        uv,
        vfirst,
        vlist,
        cfirst,
        clist,
    } = mesh;
    let mut best = 1e30f64;
    let mut jump = 0.0f64;

    for &c in &clist[cfirst[u]..cfirst[u + 1]] {
        let tri = c / 3;
        if dead[tri] != 0 {
            continue;
        }
        let h = c % 3;
        let mut bd = 1e30f32;
        let mut r: Option<usize> = None;
        for &vx in &vlist[vfirst[v]..vfirst[v + 1]] {
            let du = uv[2 * vx] - uv[2 * t[c]];
            let dv = uv[2 * vx + 1] - uv[2 * t[c] + 1];
            let d2 = du * du + dv * dv;
            if d2 < bd {
                bd = d2;
                r = Some(vx);
            }
        }
        let dist = libm::sqrt(f64::from(bd));
        if dist > jump {
            jump = dist;
        }
        let has_v = (0..3).any(|j| node[t[3 * tri + j]] == v);
        let Some(rv) = r else { continue };
        if has_v {
            continue;
        }
        let mut p = [&pos[0..3]; 3];
        let mut q = [&uv[0..2]; 3];
        for j in 0..3 {
            if j == h {
                p[j] = &pos[3 * v..3 * v + 3];
                q[j] = &uv[2 * rv..2 * rv + 2];
            } else {
                let nj = node[t[3 * tri + j]];
                p[j] = &pos[3 * nj..3 * nj + 3];
                let tj = t[3 * tri + j];
                q[j] = &uv[2 * tj..2 * tj + 2];
            }
        }
        let mut d00 = 0.0f64;
        let mut d01 = 0.0f64;
        let mut d11 = 0.0f64;
        let mut d20 = 0.0f64;
        let mut d21 = 0.0f64;
        for j in 0..3 {
            let e1 = f64::from(p[1][j] - p[0][j]);
            let e2 = f64::from(p[2][j] - p[0][j]);
            let w = f64::from(pos[3 * u + j] - p[0][j]);
            d00 += e1 * e1;
            d01 += e1 * e2;
            d11 += e2 * e2;
            d20 += w * e1;
            d21 += w * e2;
        }
        let den = d00 * d11 - d01 * d01;
        if den <= 1e-12 {
            continue;
        }
        let b1 = (d11 * d20 - d01 * d21) / den;
        let b2 = (d00 * d21 - d01 * d20) / den;
        if b1 < -0.05 || b2 < -0.05 || b1 + b2 > 1.05 {
            continue;
        }
        let iu = f64::from(q[0][0])
            + b1 * (f64::from(q[1][0]) - f64::from(q[0][0]))
            + b2 * (f64::from(q[2][0]) - f64::from(q[0][0]))
            - f64::from(uv[2 * t[c]]);
        let iv = f64::from(q[0][1])
            + b1 * (f64::from(q[1][1]) - f64::from(q[0][1]))
            + b2 * (f64::from(q[2][1]) - f64::from(q[0][1]))
            - f64::from(uv[2 * t[c] + 1]);
        let shift = libm::sqrt(iu * iu + iv * iv);
        if shift < best {
            best = shift;
        }
    }
    if best < 1e29 { best } else { jump }
}

fn simplify(
    mesh: &MiiMesh,
    textured: bool,
    in_idx: &[u16],
    ntri: usize,
    tol: f64,
    out: &mut [u16],
) -> MiiResult<usize> {
    let nv = mesh.nverts;
    let pack = mesh.pack_bytes();
    let nrm_off = mesh.pack_nrm as usize;
    let st_off = mesh.pack_st as usize;

    let mut pos = scratch(3 * nv, 0.0f32)?;
    let mut uv = scratch(2 * nv, 0.0f32)?;
    let mut node = scratch(nv, 0usize)?;
    let mut t = scratch(3 * ntri, 0usize)?;
    let mut vfirst = scratch(nv + 1, 0usize)?;
    let mut vlist = scratch(nv, 0usize)?;
    let mut cfirst = scratch(nv + 1, 0usize)?;
    let mut clist = scratch(3 * ntri, 0usize)?;
    let mut q = scratch(nv * 10, 0.0f64)?;
    let mut area = scratch(nv.max(1), 0.0f64)?;
    let mut dead = scratch(ntri.max(1), 0u8)?;

    let mut nr = scratch(3 * nv, 0i8)?;
    for i in 0..3 * nv {
        nr[i] = pack[nrm_off + i] as i8;
    }

    let pos_div = (1u32 << mesh.pos_frac) as f32;
    let st_div = (1u32 << mesh.st_frac) as f32;
    let mut scale = 1.0f32;

    for i in 0..nv {
        for j in 0..3 {
            let at = (3 * i + j) * 2;
            let val = i16::from_ne_bytes([pack[at], pack[at + 1]]);
            pos[3 * i + j] = f32::from(val) / pos_div;
            scale = scale.max(libm::fabsf(pos[3 * i + j]));
        }
        for j in 0..2 {
            let at = st_off + (2 * i + j) * 2;
            let val = i16::from_ne_bytes([pack[at], pack[at + 1]]);
            uv[2 * i + j] = f32::from(val) / st_div;
        }
        node[i] = i;
        for j in 0..i {
            if node[j] == j && pack[6 * j..6 * j + 6] == pack[6 * i..6 * i + 6] {
                node[i] = j;
                break;
            }
        }
    }
    for i in 0..3 * ntri {
        t[i] = usize::from(in_idx[i]);
    }
    for i in 0..nv {
        vfirst[node[i] + 1] += 1;
    }
    for i in 0..nv {
        vfirst[i + 1] += vfirst[i];
    }
    cfirst.copy_from_slice(&vfirst);
    for i in 0..nv {
        vlist[cfirst[node[i]]] = i;
        cfirst[node[i]] += 1;
    }

    for i in 0..ntri {
        let mut n = cross3(
            &pos[3 * node[t[3 * i]]..3 * node[t[3 * i]] + 3],
            &pos[3 * node[t[3 * i + 1]]..3 * node[t[3 * i + 1]] + 3],
            &pos[3 * node[t[3 * i + 2]]..3 * node[t[3 * i + 2]] + 3],
        );
        let l = libm::sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
        if l <= 0.0 {
            continue;
        }
        for nj in &mut n {
            *nj /= l;
        }
        let p0 = &pos[3 * node[t[3 * i]]..3 * node[t[3 * i]] + 3];
        let d0 = -(n[0] * f64::from(p0[0]) + n[1] * f64::from(p0[1]) + n[2] * f64::from(p0[2]));
        for j in 0..3 {
            let nd = node[t[3 * i + j]];
            quad_add_plane(&mut q[10 * nd..10 * nd + 10], n, d0, l / 2.0);
            area[nd] += l / 2.0;
        }
        for e in 0..3 {
            let a = node[t[3 * i + e]];
            let b = node[t[3 * i + (e + 1) % 3]];
            let mut shared = false;
            for k in 0..ntri {
                if k == i {
                    continue;
                }
                let c0 = node[t[3 * k]];
                let c1 = node[t[3 * k + 1]];
                let c2 = node[t[3 * k + 2]];
                if (c0 == a || c1 == a || c2 == a) && (c0 == b || c1 == b || c2 == b) {
                    shared = true;
                    break;
                }
            }
            if shared {
                continue;
            }
            let d = [
                f64::from(pos[3 * b] - pos[3 * a]),
                f64::from(pos[3 * b + 1] - pos[3 * a + 1]),
                f64::from(pos[3 * b + 2] - pos[3 * a + 2]),
            ];
            let mut s = [
                d[1] * n[2] - d[2] * n[1],
                d[2] * n[0] - d[0] * n[2],
                d[0] * n[1] - d[1] * n[0],
            ];
            let sl = libm::sqrt(s[0] * s[0] + s[1] * s[1] + s[2] * s[2]);
            if sl <= 0.0 {
                continue;
            }
            for sj in &mut s {
                *sj /= sl;
            }
            let sd = -(s[0] * f64::from(pos[3 * a])
                + s[1] * f64::from(pos[3 * a + 1])
                + s[2] * f64::from(pos[3 * a + 2]));
            let w = 100.0 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            quad_add_plane(&mut q[10 * a..10 * a + 10], s, sd, w);
            quad_add_plane(&mut q[10 * b..10 * b + 10], s, sd, w);
        }
    }

    let mut alive = ntri;
    let mut tries = 0usize;
    while alive > 2 {
        if textured {
            cfirst.fill(0);
            for i in 0..3 * ntri {
                if dead[i / 3] == 0 {
                    cfirst[node[t[i]] + 1] += 1;
                }
            }
            for i in 0..nv {
                cfirst[i + 1] += cfirst[i];
            }
            for i in 0..3 * ntri {
                if dead[i / 3] == 0 {
                    let ni = node[t[i]];
                    clist[cfirst[ni]] = i;
                    cfirst[ni] += 1;
                }
            }
            for i in (1..=nv).rev() {
                cfirst[i] = cfirst[i - 1];
            }
            cfirst[0] = 0;
        }

        let mut best = 1e300f64;
        let mut bu: Option<usize> = None;
        let mut bv = 0usize;

        for i in 0..ntri {
            if dead[i] != 0 {
                continue;
            }
            for e in 0..6 {
                let u = node[t[3 * i + e % 3]];
                let v = node[t[3 * i + (e % 3 + if e < 3 { 1 } else { 2 }) % 3]];
                let qc = quad_sum_at(
                    &q[10 * u..10 * u + 10],
                    &q[10 * v..10 * v + 10],
                    &pos[3 * v..3 * v + 3],
                );
                let mut c =
                    libm::sqrt((if qc > 0.0 { qc } else { 0.0 }) / (area[u] + area[v] + 1e-6));
                if textured && c < best {
                    let tc = tex_shift(
                        TexShiftMesh {
                            t: &t,
                            dead: &dead,
                            node: &node,
                            pos: &pos,
                            uv: &uv,
                            vfirst: &vfirst,
                            vlist: &vlist,
                            cfirst: &cfirst,
                            clist: &clist,
                        },
                        u,
                        v,
                    );
                    if tc * f64::from(scale) > c {
                        c = tc * f64::from(scale);
                    }
                }
                if c < best {
                    best = c;
                    bu = Some(u);
                    bv = v;
                }
            }
        }

        let Some(bu) = bu else { break };
        if best > tol {
            break;
        }

        let mut ok = true;
        for i in 0..ntri {
            if !ok {
                break;
            }
            if dead[i] != 0 {
                continue;
            }
            let mut h: isize = -1;
            let mut has_v = false;
            for j in 0..3 {
                if node[t[3 * i + j]] == bv {
                    has_v = true;
                }
                if node[t[3 * i + j]] == bu {
                    h = j as isize;
                }
            }
            if h < 0 || has_v {
                continue;
            }
            let mut p = [&pos[0..3]; 3];
            for j in 0..3 {
                let nj = node[t[3 * i + j]];
                p[j] = &pos[3 * nj..3 * nj + 3];
            }
            let n0 = cross3(p[0], p[1], p[2]);
            p[h as usize] = &pos[3 * bv..3 * bv + 3];
            let n1 = cross3(p[0], p[1], p[2]);
            let dot = n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2];
            let l0 = libm::sqrt(n0[0] * n0[0] + n0[1] * n0[1] + n0[2] * n0[2]);
            let l1 = libm::sqrt(n1[0] * n1[0] + n1[1] * n1[1] + n1[2] * n1[2]);
            if dot <= 0.5 * l0 * l1 {
                ok = false;
            }
        }
        if !ok {
            tries += 1;
            if tries > 4 * ntri {
                break;
            }
            quad_add_plane(&mut q[10 * bu..10 * bu + 10], [0.0, 0.0, 0.0], 1.0, 1e9);
            continue;
        }

        for j in 0..10 {
            q[10 * bv + j] += q[10 * bu + j];
        }
        area[bv] += area[bu];

        for i in 0..ntri {
            if dead[i] != 0 {
                continue;
            }
            let has_v = (0..3).any(|j| node[t[3 * i + j]] == bv);
            let has_u = (0..3).any(|j| node[t[3 * i + j]] == bu);
            if !has_u {
                continue;
            }
            if has_v {
                dead[i] = 1;
                alive -= 1;
                continue;
            }
            for j in 0..3 {
                let c = t[3 * i + j];
                if node[c] != bu {
                    continue;
                }
                let mut r = bv;
                let mut bd = 1e30f32;
                for &y in &vlist[vfirst[bv]..vfirst[bv + 1]] {
                    let du = uv[2 * y] - uv[2 * c];
                    let dv = uv[2 * y + 1] - uv[2 * c + 1];
                    let mut dn = 0.0f32;
                    for k in 0..3 {
                        let d = f32::from(nr[3 * y + k]) - f32::from(nr[3 * c + k]);
                        dn += d * d / 4096.0;
                    }
                    let d = du * du + dv * dv + 0.1 * dn;
                    if d < bd {
                        bd = d;
                        r = y;
                    }
                }
                t[3 * i + j] = r;
            }
        }
    }

    let mut j = 0usize;
    for i in 0..ntri {
        if dead[i] == 0 {
            out[3 * j] = t[3 * i] as u16;
            out[3 * j + 1] = t[3 * i + 1] as u16;
            out[3 * j + 2] = t[3 * i + 2] as u16;
            j += 1;
        }
    }
    Ok(j)
}

/// Builds `n` coarser LOD index lists for `mesh` after its full index list.
pub(crate) fn head_lods(mesh: &mut MiiMesh, textured: bool, n: usize, scale: f32) -> MiiResult<()> {
    if mesh.count == 0 || n == 0 {
        return Ok(());
    }
    let n = n.min(MII_HEAD_LODS);
    let entries = mesh.count.checked_mul(n + 1).ok_or(MiiError::Mem)?;
    mesh.idx
        .try_reserve_exact(entries.saturating_sub(mesh.idx.len()))
        .map_err(|_| MiiError::Mem)?;
    mesh.idx.resize(entries, 0);
    let mut at = mesh.count;
    let mut prev = mesh.count / 3;
    let mut from = 0usize;

    for (l, &tol_base) in HEAD_TOL.iter().enumerate().take(n) {
        let got = if prev <= 4 {
            mesh.idx.copy_within(from..from + 3 * prev, at);
            prev
        } else {
            let mut tmp = scratch(3 * prev, 0u16)?;
            let got = simplify(
                mesh,
                textured,
                &mesh.idx[from..from + 3 * prev],
                prev,
                f64::from(tol_base * scale),
                &mut tmp,
            )?;
            mesh.idx[at..at + 3 * got].copy_from_slice(&tmp[..3 * got]);
            got
        };
        mesh.lod_first[l] = at as u32;
        mesh.lod_count[l] = 3 * got;
        from = at;
        at += 3 * got;
        prev = got;
    }
    mesh.idx.truncate(at);
    mesh.lods = n;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_reject_invalid_counts_before_writing() {
        let mut out = [11; 3];
        let mut lengths = [7];
        for count in [usize::MAX, 2] {
            assert_eq!(
                mii_strips(&[0, 1, 2], count, &mut out, &mut lengths),
                Err(MiiError::Arg)
            );
        }
        assert_eq!(out, [11; 3]);
        assert_eq!(lengths, [7]);
        assert_eq!(scratch(usize::MAX, 0u16), Err(MiiError::Mem));
    }
}
