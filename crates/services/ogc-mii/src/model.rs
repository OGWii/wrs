//! Built Mii models, part sharing cache, and pose specification.
//!
//! Port of HBC Reborn's `sdk/mii/miidraw.c` model builder and part cache.

use alloc::sync::{Arc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::body::{MII_BODY_BONES, MII_PALETTES, MiiBody, mii_body_pose};
use crate::error::{MiiError, MiiResult};
use crate::face::{
    FAV_COLORS, GLASS_COLORS, HAIR_COLORS, MII_EXPR_COUNT, MII_EXPR_NORMAL, MII_EXPRS_ALL,
    MII_TEX_CAP, MII_TEX_COUNT, MII_TEX_FACE, MII_TEX_GLASS, MII_TEX_NOSELINE, MiiTex, SKIN_COLORS,
    SharedTexBacking, SharedTexData, bake_texture, make_mask, mii_expr_bit, pick, rgba_as5,
    rgba_u32,
};
#[cfg(target_arch = "powerpc")]
use crate::geometry::list_bytes;
use crate::geometry::{
    MII_HEAD_LODS, MiiMesh, ShapeFormat, ShapePlacement, SharedMeshData, head_lods, load_shape,
    make_fallback_body, pack_mesh, unpack_raw_mii,
};
use crate::record::{Mii, RawMii};
#[cfg(target_arch = "powerpc")]
use crate::resource::AlignedBuf;
use crate::resource::{
    A_BEARD, A_CAP, A_CAPTEX, A_FACELINE, A_FACETEX, A_FOREHEAD, A_GLASS, A_GLASSTEX, A_HAIR,
    A_MASK, A_NLINE, A_NLINETEX, A_NOSE, MiiResource,
};

pub const MII_PART_BEARD: usize = 0;
pub const MII_PART_NOSE: usize = 1;
pub const MII_PART_FOREHEAD: usize = 2;
pub const MII_PART_HAIR: usize = 3;
pub const MII_PART_CAP: usize = 4;
pub const MII_PART_FACELINE: usize = 5;
pub const MII_PART_MASK: usize = 6;
pub const MII_PART_NOSELINE: usize = 7;
pub const MII_PART_GLASS: usize = 8;
pub const MII_HEAD_PARTS: usize = 9;
pub const MII_BODY_TORSO: usize = MII_HEAD_PARTS;
pub const MII_BODY_HIPS: usize = 10;
pub const MII_BODY_LEG: usize = 11;
pub const MII_BODY_SHOE: usize = 12;
pub const MII_BODY_ARM: usize = 13;
pub const MII_BODY_HAND: usize = 14;
pub const MII_BODY_NECK: usize = 15;
pub const MII_PARTS: usize = 16;

#[cfg(target_arch = "powerpc")]
pub(crate) static TEX_FREED: AtomicBool = AtomicBool::new(false);

/// Minimal `#![no_std]` spinlock for internal scratch state (`pose_memo`, palettes, `MiiCache`).
#[derive(Debug)]
pub(crate) struct SpinLock<T> {
    locked: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: Access to `value` is mutually excluded by `locked`.
unsafe impl<T: Send> Send for SpinLock<T> {}
// SAFETY: Access to `value` is mutually excluded by `locked`.
unsafe impl<T: Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    pub(crate) fn lock(&self) -> SpinGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        SpinGuard { lock: self }
    }
}

pub(crate) struct SpinGuard<'a, T> {
    lock: &'a SpinLock<T>,
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: The guard holds exclusive lock ownership.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: The guard holds exclusive lock ownership.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
    }
}

/// Posing parameters for a Mii (angles in radians, `0` = standing facing `+Z`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MiiPose {
    pub yaw: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub head_roll: f32,
    pub arm_raise: [f32; 2],
    pub arm_swing: [f32; 2],
    pub leg_swing: [f32; 2],
    pub bob: f32,
    pub breathe: f32,
    pub expression: i32,
    pub head_only: bool,
    pub anim: i32,
    pub frame: f32,
    pub from_anim: i32,
    pub from_frame: f32,
    pub from_weight: f32,
    pub reuse: bool,
    pub lod: i32,
    pub shadow: bool,
    pub shadow_drop: f32,
}

/// Content-addressed sharing cache for identical head parts, textures, and masks.
#[derive(Clone, Debug)]
pub struct MiiCache {
    inner: Arc<SpinLock<MiiCacheInner>>,
}

#[derive(Default, Debug)]
struct MiiCacheInner {
    tex_entries: Vec<Weak<SharedTexData>>,
    mesh_entries: Vec<Weak<SharedMeshData>>,
}

impl Default for MiiCache {
    fn default() -> Self {
        Self::new()
    }
}

fn fnv1a_bytes(mut h: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        h = (h ^ u32::from(b)).wrapping_mul(16777619u32);
    }
    h
}

impl MiiCache {
    /// Creates an empty part-sharing cache.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(SpinLock::new(MiiCacheInner::default())),
        }
    }

    /// Returns `(distinct_entries, total_bytes, total_users)` currently held by live models.
    pub fn stats(&self) -> (usize, u32, usize) {
        let mut inner = self.inner.lock();
        let mut entries = 0usize;
        let mut bytes = 0u32;
        let mut users = 0usize;

        inner.tex_entries.retain(|w| {
            if let Some(arc) = w.upgrade() {
                entries += 1;
                bytes = bytes.saturating_add(arc.byte_len());
                // Subtract 1 for the temporary upgrade `arc` itself.
                users += Arc::strong_count(&arc) - 1;
                true
            } else {
                false
            }
        });
        inner.mesh_entries.retain(|w| {
            if let Some(arc) = w.upgrade() {
                entries += 1;
                bytes = bytes.saturating_add(arc.byte_len());
                users += Arc::strong_count(&arc) - 1;
                true
            } else {
                false
            }
        });
        (entries, bytes, users)
    }

    pub(crate) fn share_tex(&self, t: &mut MiiTex) {
        #[cfg(not(target_arch = "powerpc"))]
        {
            if t.rgba.is_empty() || t.shared.is_some() {
                return;
            }
            let h = fnv1a_bytes(2166136261u32, &t.rgba);
            let mut inner = self.inner.lock();
            inner.tex_entries.retain(|w| w.strong_count() > 0);
            for w in &inner.tex_entries {
                if let Some(arc) = w.upgrade()
                    && arc.hash == h
                    && arc.as_slice() == t.rgba.as_slice()
                {
                    t.rgba.clear();
                    t.rgba.shrink_to_fit();
                    t.shared = Some(arc);
                    return;
                }
            }
            let rgba = core::mem::take(&mut t.rgba);
            let arc = Arc::new(SharedTexData {
                hash: h,
                bytes: SharedTexBacking::Rgba(rgba),
            });
            inner.tex_entries.push(Arc::downgrade(&arc));
            t.shared = Some(arc);
        }
        #[cfg(target_arch = "powerpc")]
        {
            let Some(gx) = t.gx.take() else {
                t.init_gx_obj();
                return;
            };
            let h = fnv1a_bytes(2166136261u32, &gx);
            let mut inner = self.inner.lock();
            inner.tex_entries.retain(|w| w.strong_count() > 0);
            for w in &inner.tex_entries {
                if let Some(arc) = w.upgrade()
                    && arc.hash == h
                    && arc.as_slice() == &gx[..]
                {
                    t.shared = Some(arc);
                    t.init_gx_obj();
                    return;
                }
            }
            let arc = Arc::new(SharedTexData {
                hash: h,
                bytes: SharedTexBacking::Gx(gx),
            });
            inner.tex_entries.push(Arc::downgrade(&arc));
            t.shared = Some(arc);
            t.init_gx_obj();
        }
    }

    fn whole_hash(mesh: &MiiMesh) -> u32 {
        let mut h = fnv1a_bytes(2166136261u32, mesh.pack_bytes());
        for &idx in &mesh.idx[..mesh.count] {
            h = fnv1a_bytes(h, &idx.to_ne_bytes());
        }
        h
    }

    fn mesh_twin(&self, mesh: &mut MiiMesh, lods: usize) -> bool {
        if mesh.count == 0 {
            return false;
        }
        let h = Self::whole_hash(mesh);
        mesh.whole = h;

        let mut inner = self.inner.lock();
        inner.mesh_entries.retain(|w| w.strong_count() > 0);
        for w in &inner.mesh_entries {
            let Some(arc) = w.upgrade() else { continue };
            if arc.whole != h
                || arc.count != mesh.count
                || arc.lods != lods
                || &arc.pack[..] != mesh.pack_bytes()
            {
                continue;
            }
            let whole_matches = {
                #[cfg(not(target_arch = "powerpc"))]
                {
                    arc.idx.len() >= mesh.count && arc.idx[..mesh.count] == mesh.idx[..mesh.count]
                }
                #[cfg(target_arch = "powerpc")]
                {
                    let whole_size = if arc.lods > 0 {
                        arc.lod_at[0] as usize
                    } else {
                        arc.dl.len()
                    };
                    let width = if mesh.nverts < 256 { 1 } else { 2 };
                    if let Ok(b) = list_bytes(&mesh.idx[..mesh.count], width) {
                        b.len() == whole_size && b[..] == arc.dl[..whole_size]
                    } else {
                        false
                    }
                }
            };
            if whole_matches {
                mesh.pack = None;
                mesh.idx.clear();
                mesh.idx.shrink_to_fit();
                #[cfg(target_arch = "powerpc")]
                {
                    mesh.v.clear();
                    mesh.v.shrink_to_fit();
                    mesh.dl = None;
                    mesh.dl_size = arc.dl.len() as u32;
                }
                mesh.lods = arc.lods;
                mesh.lod_count = arc.lod_count;
                mesh.lod_first = arc.lod_first;
                mesh.lod_at = arc.lod_at;
                mesh.lod_size = arc.lod_size;
                mesh.shared = Some(arc);
                return true;
            }
        }
        false
    }

    fn share_mesh(&self, mesh: &mut MiiMesh) {
        if mesh.count == 0 || mesh.shared.is_some() {
            return;
        }
        let Some(pack) = mesh.pack.take() else {
            return;
        };
        #[cfg(not(target_arch = "powerpc"))]
        {
            let mut h = fnv1a_bytes(2166136261u32, &pack);
            for &idx in &mesh.idx {
                h = fnv1a_bytes(h, &idx.to_ne_bytes());
            }
            let mut inner = self.inner.lock();
            inner.mesh_entries.retain(|w| w.strong_count() > 0);
            for w in &inner.mesh_entries {
                if let Some(arc) = w.upgrade()
                    && arc.hash == h
                    && arc.pack[..] == pack[..]
                    && arc.idx == mesh.idx
                {
                    mesh.idx.clear();
                    mesh.idx.shrink_to_fit();
                    mesh.shared = Some(arc);
                    return;
                }
            }
            let idx = core::mem::take(&mut mesh.idx);
            let arc = Arc::new(SharedMeshData {
                hash: h,
                whole: mesh.whole,
                count: mesh.count,
                lods: mesh.lods,
                lod_count: mesh.lod_count,
                lod_first: mesh.lod_first,
                lod_at: mesh.lod_at,
                lod_size: mesh.lod_size,
                pack,
                idx,
            });
            inner.mesh_entries.push(Arc::downgrade(&arc));
            mesh.shared = Some(arc);
        }
        #[cfg(target_arch = "powerpc")]
        {
            let Some(dl) = mesh.dl.take() else {
                mesh.pack = Some(pack);
                return;
            };
            let mut h = fnv1a_bytes(2166136261u32, &pack);
            h = fnv1a_bytes(h, &dl);
            let mut inner = self.inner.lock();
            inner.mesh_entries.retain(|w| w.strong_count() > 0);
            for w in &inner.mesh_entries {
                if let Some(arc) = w.upgrade()
                    && arc.hash == h
                    && arc.pack[..] == pack[..]
                    && arc.dl[..] == dl[..]
                {
                    mesh.shared = Some(arc);
                    return;
                }
            }
            let arc = Arc::new(SharedMeshData {
                hash: h,
                whole: mesh.whole,
                count: mesh.count,
                lods: mesh.lods,
                lod_count: mesh.lod_count,
                lod_first: mesh.lod_first,
                lod_at: mesh.lod_at,
                lod_size: mesh.lod_size,
                pack,
                dl,
            });
            inner.mesh_entries.push(Arc::downgrade(&arc));
            mesh.shared = Some(arc);
        }
    }
}

/// Options controlling `mii_model_build`.
#[derive(Clone, Debug, Default)]
pub struct MiiModelOpts {
    /// Face texture resolution: `32`, `64`, `128`, or `256` (`0` = `128`).
    pub mask_size: usize,
    /// Bitmask of expressions (`MII_EXPR_BIT`); `0` builds all 7 expressions.
    pub expressions: u32,
    /// Optional shared cache across models.
    pub cache: Option<MiiCache>,
    /// Number of head LODs (`0..=MII_HEAD_LODS`).
    pub lods: usize,
    /// Build expression faces on GPU via `mii_model_make_faces` (PowerPC only).
    pub gpu_faces: bool,
}

/// Scratch GPU/pose buffers updated during `mii_draw` / `mii_body_pose`.
#[derive(Debug, Default)]
pub(crate) struct MiiModelScratch {
    pub(crate) pal_pos: Vec<[[f32; 4]; 3]>,
    pub(crate) pal_nrm: Vec<[[f32; 3]; 3]>,
    pub(crate) pal_env: Vec<[[f32; 4]; 3]>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) pal_pos_aligned: Option<AlignedBuf>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) pal_nrm_aligned: Option<AlignedBuf>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) pal_env_aligned: Option<AlignedBuf>,
    pub(crate) last_pm: Vec<[[f32; 4]; 3]>,
    pub(crate) last_w: Vec<[[f32; 4]; 3]>,
    #[cfg(target_arch = "powerpc")]
    pub(crate) last_head: [[f32; 4]; 3],
    pub(crate) posed: bool,
    pub(crate) pal_next: usize,
    pub(crate) pal_size: usize,
    #[cfg(target_arch = "powerpc")]
    pub(crate) head_dl: [[Option<AlignedBuf>; 2]; MII_HEAD_LODS + 1],
}

/// A built Mii character model (head meshes, textures, expression masks, and body).
#[derive(Debug)]
pub struct MiiModel {
    pub m: Mii,
    pub part: [MiiMesh; MII_PARTS],
    pub tex: [MiiTex; MII_TEX_COUNT],
    pub mask: [MiiTex; MII_EXPR_COUNT],
    pub body_scale: [f32; 2],
    pub head_y: f32,
    pub shoulder: [f32; 3],
    pub hip: [f32; 3],
    pub arm_len: f32,
    pub shoe: [f32; 2],
    pub body: Option<Arc<MiiBody>>,
    pub bone_scale: [[f32; 3]; MII_BODY_BONES],
    pub ground: f32,
    pub skin_pos: Vec<f32>,
    pub skin_nrm: Vec<f32>,
    pub shirt: u32,
    pub pants: u32,
    pub mask_size: usize,
    pub expressions: u32,
    pub cache: Option<MiiCache>,
    pub gpu_faces: bool,
    pub faces_pending: bool,
    pub(crate) scratch: SpinLock<MiiModelScratch>,
}

impl Drop for MiiModel {
    fn drop(&mut self) {
        #[cfg(target_arch = "powerpc")]
        {
            for t in &self.tex {
                if t.has_gx() {
                    TEX_FREED.store(true, Ordering::Relaxed);
                }
            }
            for m in &self.mask {
                if m.has_gx() {
                    TEX_FREED.store(true, Ordering::Relaxed);
                }
            }
        }
    }
}

fn make_masks(
    res: &MiiResource,
    m: &Mii,
    size: usize,
    exprs: u32,
    cache: Option<&MiiCache>,
    gpu_faces: bool,
) -> MiiResult<(bool, [MiiTex; MII_EXPR_COUNT])> {
    #[cfg(target_arch = "powerpc")]
    if gpu_faces {
        return Ok((true, core::array::from_fn(|_| MiiTex::default())));
    }
    let _ = gpu_faces;
    let mut out: [MiiTex; MII_EXPR_COUNT] = core::array::from_fn(|_| MiiTex::default());
    for (e, slot) in out.iter_mut().enumerate() {
        if (exprs >> e) & 1 == 0 {
            continue;
        }
        *slot = make_mask(res, m, e, size)?;
        #[cfg(target_arch = "powerpc")]
        slot.upload_gx()?;
        if let Some(c) = cache {
            c.share_tex(slot);
        }
    }
    Ok((false, out))
}

impl MiiModel {
    /// Builds a full Mii model from `res`, `m`, and optional `opts`.
    pub fn build(res: &MiiResource, m: &Mii, opts: Option<&MiiModelOpts>) -> MiiResult<Self> {
        let mask_size = match opts.map_or(0, |o| o.mask_size) {
            0 => 128,
            s @ (32 | 64 | 128 | 256) => s,
            _ => return Err(MiiError::Arg),
        };
        let exprs = match opts.map_or(0, |o| o.expressions) {
            0 => MII_EXPRS_ALL,
            e => e,
        } | mii_expr_bit(MII_EXPR_NORMAL);
        let cache = opts.and_then(|o| o.cache.clone());
        let lod_req = opts.map_or(0, |o| o.lods.min(MII_HEAD_LODS));
        let gpu_faces = opts.is_some_and(|o| o.gpu_faces);

        let mut part: [MiiMesh; MII_PARTS] = core::array::from_fn(|_| MiiMesh::default());
        let mut tex: [MiiTex; MII_TEX_COUNT] = core::array::from_fn(|_| MiiTex::default());

        let mut anchors = [[0.0f32; 3]; 3];
        part[MII_PART_FACELINE] = load_shape(
            res,
            A_FACELINE,
            usize::from(m.face_type),
            ShapeFormat {
                tag: b"face",
                texcoords: true,
            },
            ShapePlacement {
                scale: 1.0,
                at: [0.0; 3],
                flip: false,
            },
            Some(&mut anchors),
        )?;
        part[MII_PART_FACELINE].tex = MII_TEX_FACE as i32;

        part[MII_PART_MASK] = load_shape(
            res,
            A_MASK,
            usize::from(m.face_type),
            ShapeFormat {
                tag: b"mask",
                texcoords: true,
            },
            ShapePlacement {
                scale: 1.0,
                at: [0.0; 3],
                flip: false,
            },
            None,
        )?;
        part[MII_PART_MASK].tex = MII_TEX_COUNT as i32;

        let hair_flip = m.hair_flip != 0;
        let hair_idx = usize::from(m.hair_type);
        part[MII_PART_HAIR] = load_shape(
            res,
            A_HAIR,
            hair_idx,
            ShapeFormat {
                tag: b"hair",
                texcoords: false,
            },
            ShapePlacement {
                scale: 1.0,
                at: anchors[2],
                flip: hair_flip,
            },
            None,
        )?;
        part[MII_PART_FOREHEAD] = load_shape(
            res,
            A_FOREHEAD,
            hair_idx,
            ShapeFormat {
                tag: b"frhd",
                texcoords: false,
            },
            ShapePlacement {
                scale: 1.0,
                at: anchors[2],
                flip: hair_flip,
            },
            None,
        )?;
        part[MII_PART_CAP] = load_shape(
            res,
            A_CAP,
            hair_idx,
            ShapeFormat {
                tag: b"cap_",
                texcoords: true,
            },
            ShapePlacement {
                scale: 1.0,
                at: anchors[2],
                flip: hair_flip,
            },
            None,
        )?;

        part[MII_PART_HAIR].color = rgba_u32(HAIR_COLORS[pick(usize::from(m.hair_color), 8)]);
        part[MII_PART_FOREHEAD].color = rgba_as5(SKIN_COLORS[pick(usize::from(m.face_color), 6)]);
        part[MII_PART_CAP].tex = MII_TEX_CAP as i32;

        if m.beard_type != 0 {
            part[MII_PART_BEARD] = load_shape(
                res,
                A_BEARD,
                usize::from(m.beard_type),
                ShapeFormat {
                    tag: b"berd",
                    texcoords: false,
                },
                ShapePlacement {
                    scale: 1.0,
                    at: anchors[1],
                    flip: false,
                },
                None,
            )?;
            part[MII_PART_BEARD].color = rgba_u32(HAIR_COLORS[pick(usize::from(m.beard_color), 8)]);
        }

        let nose_scale = 0.4 + 0.175 * f32::from(m.nose_scale);
        let mut at = anchors[0];
        at[1] += -1.5 * (f32::from(m.nose_y) - 8.0);
        part[MII_PART_NOSE] = load_shape(
            res,
            A_NOSE,
            usize::from(m.nose_type),
            ShapeFormat {
                tag: b"nose",
                texcoords: false,
            },
            ShapePlacement {
                scale: nose_scale,
                at,
                flip: false,
            },
            None,
        )?;
        part[MII_PART_NOSELINE] = load_shape(
            res,
            A_NLINE,
            usize::from(m.nose_type),
            ShapeFormat {
                tag: b"nsln",
                texcoords: true,
            },
            ShapePlacement {
                scale: nose_scale,
                at,
                flip: false,
            },
            None,
        )?;
        part[MII_PART_NOSE].color = rgba_as5(SKIN_COLORS[pick(usize::from(m.face_color), 6)]);
        part[MII_PART_NOSELINE].tex = MII_TEX_NOSELINE as i32;

        if m.glass_type != 0 {
            let g_scale = 0.4 + 0.15 * f32::from(m.glass_scale);
            let mut g_at = anchors[0];
            g_at[1] += 5.0 - 1.5 * (f32::from(m.glass_y) - 11.0);
            g_at[2] += 2.0;
            part[MII_PART_GLASS] = load_shape(
                res,
                A_GLASS,
                0,
                ShapeFormat {
                    tag: b"glas",
                    texcoords: true,
                },
                ShapePlacement {
                    scale: g_scale,
                    at: g_at,
                    flip: false,
                },
                None,
            )?;
            part[MII_PART_GLASS].tex = MII_TEX_GLASS as i32;
        }

        tex[MII_TEX_FACE] = res.texture(A_FACETEX, usize::from(m.face_tex))?;
        tex[MII_TEX_CAP] = res.texture(A_CAPTEX, hair_idx)?;
        tex[MII_TEX_NOSELINE] = res.texture(A_NLINETEX, usize::from(m.nose_type))?;
        if m.glass_type != 0 {
            tex[MII_TEX_GLASS] = res.texture(A_GLASSTEX, usize::from(m.glass_type))?;
        }

        bake_texture(
            &mut tex[MII_TEX_FACE],
            MII_TEX_FACE,
            SKIN_COLORS[pick(usize::from(m.face_color), 6)],
        );
        bake_texture(
            &mut tex[MII_TEX_CAP],
            MII_TEX_CAP,
            FAV_COLORS[pick(usize::from(m.fav_color), 12)],
        );
        bake_texture(&mut tex[MII_TEX_NOSELINE], MII_TEX_NOSELINE, [0; 3]);
        if m.glass_type != 0 {
            bake_texture(
                &mut tex[MII_TEX_GLASS],
                MII_TEX_GLASS,
                GLASS_COLORS[pick(usize::from(m.glass_color), 6)],
            );
        }

        let fb = make_fallback_body(m)?;
        for (idx, body_mesh) in fb.parts.into_iter().enumerate() {
            part[MII_BODY_TORSO + idx] = body_mesh;
        }

        for p in &mut part {
            pack_mesh(p)?;
        }

        for (i, p) in part.iter_mut().enumerate() {
            let lods = if i < MII_HEAD_PARTS { lod_req } else { 0 };
            if let Some(c) = &cache
                && c.mesh_twin(p, lods)
            {
                continue;
            }
            if lods > 0 {
                let textured = p.tex >= 0;
                let tol_scale = if i == MII_PART_HAIR { 0.5 } else { 1.0 };
                head_lods(p, textured, lods, tol_scale)?;
            }
        }

        #[cfg(target_arch = "powerpc")]
        {
            for t in &mut tex {
                t.upload_gx()?;
            }
            for p in &mut part {
                p.build_display_lists()?;
            }
        }

        if let Some(c) = &cache {
            for t in &mut tex {
                c.share_tex(t);
            }
            for p in &mut part {
                c.share_mesh(p);
            }
        }

        let (faces_pending, mask) =
            make_masks(res, m, mask_size, exprs, cache.as_ref(), gpu_faces)?;

        Ok(Self {
            m: *m,
            part,
            tex,
            mask,
            body_scale: fb.body_scale,
            head_y: fb.head_y,
            shoulder: fb.shoulder,
            hip: fb.hip,
            arm_len: fb.arm_len,
            shoe: fb.shoe,
            body: None,
            bone_scale: [[1.0; 3]; MII_BODY_BONES],
            ground: 0.0,
            skin_pos: Vec::new(),
            skin_nrm: Vec::new(),
            shirt: fb.shirt,
            pants: fb.pants,
            mask_size,
            expressions: exprs,
            cache,
            gpu_faces,
            faces_pending,
            scratch: SpinLock::new(MiiModelScratch::default()),
        })
    }

    /// Builds a model from a 74-byte `RawMii`.
    pub fn build_raw(
        res: &MiiResource,
        raw: &RawMii,
        opts: Option<&MiiModelOpts>,
    ) -> MiiResult<Self> {
        let m = unpack_raw_mii(raw);
        Self::build(res, &m, opts)
    }

    /// Convenience builder with `mask_size` and all expressions enabled.
    pub fn make(res: &MiiResource, m: &Mii, mask_size: usize) -> MiiResult<Self> {
        let opts = MiiModelOpts {
            mask_size,
            ..MiiModelOpts::default()
        };
        Self::build(res, m, Some(&opts))
    }

    /// Convenience builder from a 74-byte `RawMii` with `mask_size` and all expressions enabled.
    pub fn make_raw(res: &MiiResource, raw: &RawMii, mask_size: usize) -> MiiResult<Self> {
        let m = unpack_raw_mii(raw);
        Self::make(res, &m, mask_size)
    }

    /// Rebuilds the model's expression face masks at `mask_size` (`32`, `64`, `128`, or `256`).
    pub fn set_mask_size(&mut self, res: &MiiResource, mask_size: usize) -> MiiResult<()> {
        if mask_size != 32 && mask_size != 64 && mask_size != 128 && mask_size != 256 {
            return Err(MiiError::Arg);
        }
        if mask_size == self.mask_size {
            return Ok(());
        }
        #[cfg(target_arch = "powerpc")]
        if self.gpu_faces {
            self.mask_size = mask_size;
            self.faces_pending = true;
            return Ok(());
        }
        let (pending, fresh) = make_masks(
            res,
            &self.m,
            mask_size,
            self.expressions,
            self.cache.as_ref(),
            self.gpu_faces,
        )?;
        #[cfg(target_arch = "powerpc")]
        for old in &self.mask {
            if old.has_gx() {
                TEX_FREED.store(true, Ordering::Relaxed);
            }
        }
        self.mask = fresh;
        self.mask_size = mask_size;
        self.faces_pending = pending;
        Ok(())
    }

    /// Attaches a loaded Wii body (`maleBody.brres` or `femaleBody.brres`), freeing fallback parts.
    pub fn set_body(&mut self, body: Arc<MiiBody>) -> MiiResult<()> {
        if body.nverts == 0 {
            return Err(MiiError::Arg);
        }
        let pal_size = (body.nmatrices + 7) & !7;
        let pal_entries = pal_size * MII_PALETTES;

        let pal_pos = vec![[[0.0f32; 4]; 3]; pal_entries];
        let pal_nrm = vec![[[0.0f32; 3]; 3]; pal_entries];
        let pal_env = vec![[[0.0f32; 4]; 3]; pal_entries];
        #[cfg(target_arch = "powerpc")]
        let pal_pos_aligned = Some(AlignedBuf::new_zeroed(pal_entries * 48)?);
        #[cfg(target_arch = "powerpc")]
        let pal_nrm_aligned = Some(AlignedBuf::new_zeroed(pal_entries * 36)?);
        #[cfg(target_arch = "powerpc")]
        let pal_env_aligned = Some(AlignedBuf::new_zeroed(pal_entries * 48)?);
        let last_pm = vec![[[0.0f32; 4]; 3]; body.nbones];
        let last_w = vec![[[0.0f32; 4]; 3]; body.nbones];

        // Compute per-bone scales from height and build.
        let h = f32::from(self.m.height);
        let b = f32::from(self.m.build);
        let sx = ((b * (h * 0.47 / 128.0 + 0.4)) / 128.0 + h * 0.23 / 128.0 + 0.4) / 0.8325;
        let sy = (h * 0.77 / 128.0 + 0.5) / 0.885;
        let mut bone_scale = [[1.0f32; 3]; MII_BODY_BONES];
        for (i, bn) in body.bone[..body.nbones].iter().enumerate() {
            let n = bn.name_str();
            if n.starts_with("wrist") || n.starts_with("ankle") {
                bone_scale[i] = [sx, sx, sx];
            } else if n == "head" {
                bone_scale[i] = [if sy > 1.0 { sy } else { 1.0 }, sx, sx];
            } else if n == "chest" || n == "hip" || n.starts_with("arm_") || n.starts_with("foot_")
            {
                bone_scale[i] = [sy, sx, sx];
            }
        }

        self.body = Some(Arc::clone(&body));
        self.bone_scale = bone_scale;
        for p in &mut self.part[MII_HEAD_PARTS..MII_PARTS] {
            p.free();
        }
        self.skin_pos.clear();
        self.skin_nrm.clear();
        {
            let mut sc = self.scratch.lock();
            sc.pal_pos = pal_pos;
            sc.pal_nrm = pal_nrm;
            sc.pal_env = pal_env;
            #[cfg(target_arch = "powerpc")]
            {
                sc.pal_pos_aligned = pal_pos_aligned;
                sc.pal_nrm_aligned = pal_nrm_aligned;
                sc.pal_env_aligned = pal_env_aligned;
            }
            sc.last_pm = last_pm;
            sc.last_w = last_w;
            sc.posed = false;
            sc.pal_next = 0;
            sc.pal_size = pal_size;
        }

        // Lift feet to Y = 0 in the standing pose.
        self.ground = 0.0;
        let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
        let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
        mii_body_pose(self, None, &mut rot, &mut pos);
        let mut min_y = 1e9f32;
        for i in 0..body.nverts {
            let bn = usize::from(body.vbone[i]);
            let s = self.bone_scale[bn];
            let v = &body.vpos[3 * i..3 * i + 3];
            let y = pos[bn][1]
                + rot[bn][1][0] * v[0] * s[0]
                + rot[bn][1][1] * v[1] * s[1]
                + rot[bn][1][2] * v[2] * s[2];
            if y < min_y {
                min_y = y;
            }
        }
        self.ground = -min_y;

        mii_body_pose(self, None, &mut rot, &mut pos);
        self.head_y = pos[body.head][1];
        self.shoulder[0] = 30.0 * self.bone_scale[body.head][1];
        Ok(())
    }

    /// Returns `(top, half_width)` bounds of a standing Mii (feet at `Y = 0`).
    pub fn bounds(&self, head_only: bool) -> (f32, f32) {
        let head_top = 72.0f32;
        let head_half = 36.0f32;
        if head_only {
            return (head_top, head_half);
        }
        let top = self.head_y + head_top;
        let mut half = if self.body.is_some() {
            self.shoulder[0] + 10.0
        } else {
            self.shoulder[0] + 0.8 * self.arm_len * self.body_scale[1] + 6.0
        };
        if half < head_half {
            half = head_half;
        }
        (top, half)
    }
}

/// Builds a Mii model from `res`, `m`, and optional `opts`.
pub fn mii_model_build(
    res: &MiiResource,
    m: &Mii,
    opts: Option<&MiiModelOpts>,
) -> MiiResult<MiiModel> {
    MiiModel::build(res, m, opts)
}

/// Builds a Mii model with `mask_size` and all expressions enabled.
pub fn mii_model_make(res: &MiiResource, m: &Mii, mask_size: usize) -> MiiResult<MiiModel> {
    MiiModel::make(res, m, mask_size)
}

/// Rebuilds `model`'s expression masks at `mask_size`.
pub fn mii_model_set_mask_size(
    model: &mut MiiModel,
    res: &MiiResource,
    mask_size: usize,
) -> MiiResult<()> {
    model.set_mask_size(res, mask_size)
}

/// Attaches a loaded `MiiBody` to `model`.
pub fn mii_model_set_body(model: &mut MiiModel, body: Arc<MiiBody>) -> MiiResult<()> {
    model.set_body(body)
}

/// Returns `(top, half_width)` bounds for `model`.
pub fn mii_model_bounds(model: &MiiModel, head_only: bool) -> (f32, f32) {
    model.bounds(head_only)
}
