//! Wii GX hardware rendering for Mii models, bodies, icons, GPU faces, and effects.
//!
//! Port of HBC Reborn's `sdk/mii/miidraw.c` and `sdk/mii/miifx.c` GX backends.

use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::PI;
use core::ffi::c_void;
use core::sync::atomic::Ordering;

use ogc_cache::{dc_flush_range, dc_invalidate_range, dc_zero_range};
use ogc_gu::{GuVector, Mtx, Mtx44};
use ogc_gx as gx;
use ogc_gx_sys as gxs;

use crate::body::{MII_PALETTES, mii_body_shadow, mii_body_world};
use crate::error::{MiiError, MiiResult};
use crate::face::{
    MII_EXPR_COUNT, MII_EXPR_NORMAL, MII_TEX_COUNT, MII_TEX_GLASS, MII_TEX_NOSELINE, MiiTex,
    PartKind, PartOrigin, expression, face_layout, mii_tex_rgb5a3_size,
};
use crate::fx::{MiiFxState, ParticleDrawInfo};
use crate::geometry::{HEAD_TOL, MiiMesh};
use crate::model::{
    MII_PART_BEARD, MII_PART_CAP, MII_PART_FACELINE, MII_PART_FOREHEAD, MII_PART_GLASS,
    MII_PART_HAIR, MII_PART_MASK, MII_PART_NOSE, MII_PART_NOSELINE, MiiModel, MiiPose, TEX_FREED,
};
use crate::resource::{A_EYE, A_EYEBROW, A_MOLE, A_MOUTH, A_MUSTACHE, AlignedBuf, MiiResource};

#[inline]
fn mtx_identity() -> Mtx {
    let mut m: Mtx = [[0.0; 4]; 3];
    // SAFETY: `m` is a valid `Mtx`.
    unsafe { ogc_gu::mtx_identity(&mut m) };
    m
}

#[inline]
fn mtx_mul(a: &Mtx, b: &Mtx) -> Mtx {
    let mut out: Mtx = [[0.0; 4]; 3];
    // SAFETY: `a`, `b`, and `out` are valid `Mtx` pointers; `ogc_gu::mtx_concat` uses pure scalar math.
    unsafe { ogc_gu::mtx_concat(a, b, &mut out) };
    out
}

#[inline]
fn mtx_trans(x: f32, y: f32, z: f32) -> Mtx {
    let mut m: Mtx = [[0.0; 4]; 3];
    // SAFETY: `m` is a valid `Mtx`.
    unsafe {
        ogc_gu::mtx_identity(&mut m);
        ogc_gu::mtx_trans(&mut m, x, y, z);
    }
    m
}

#[inline]
fn mtx_rot(axis: u8, rad: f32) -> Mtx {
    let mut m: Mtx = [[0.0; 4]; 3];
    // SAFETY: `m` is a valid `Mtx`.
    unsafe { ogc_gu::mtx_rot_rad(&mut m, axis as core::ffi::c_char, rad) };
    m
}

#[inline]
fn mtx_scale(x: f32, y: f32, z: f32) -> Mtx {
    let mut m: Mtx = [[0.0; 4]; 3];
    // SAFETY: `m` is a valid `Mtx`.
    unsafe { ogc_gu::mtx_scale(&mut m, x, y, z) };
    m
}

fn load_to(view: &Mtx, model: &Mtx, slot: u32) {
    let mv = mtx_mul(view, model);
    let mut inv: Mtx = [[0.0; 4]; 3];
    let mut nrm: Mtx = [[0.0; 4]; 3];
    // SAFETY: `mv`, `inv`, and `nrm` are valid `Mtx` pointers.
    unsafe {
        gx::load_pos_mtx_imm(&mv, slot);
        if ogc_gu::mtx_inverse(&mv, &mut inv) != 0 {
            ogc_gu::mtx_transpose(&inv, &mut nrm);
        } else {
            nrm = mv;
        }
        gx::load_nrm_mtx_imm(&nrm, slot);
    }
}

#[inline]
fn load_mtx0(view: &Mtx, model: &Mtx) {
    load_to(view, model, gx::GX_PNMTX0);
}

fn part_state(mesh: &MiiMesh, tex: Option<&gx::GxTexObj>, texmap: u32) {
    let w = if mesh.nverts < 256 {
        gx::GX_INDEX8
    } else {
        gx::GX_INDEX16
    };
    let pack = mesh.pack_bytes();

    // SAFETY: All pointers in `pack` and `tex` are valid and 32-byte aligned for GX DMA.
    unsafe {
        if tex.is_some() || texmap == gx::GX_TEXMAP1 {
            if let Some(t) = tex {
                let _ =
                    gx::load_tex_obj(t as *const gx::GxTexObj as *mut gx::GxTexObj, texmap as u8);
            }
            gx::set_chan_mat_color(
                i32::from(gx::GX_COLOR0A0),
                gx::GxColor {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            );
            gx::set_tev_order(
                gx::GX_TEVSTAGE0,
                gx::GX_TEXCOORD0 as u8,
                texmap,
                gx::GX_COLOR0A0,
            );
            gx::set_tev_op(gx::GX_TEVSTAGE0, gx::GX_MODULATE);
        } else {
            gx::set_chan_mat_color(
                i32::from(gx::GX_COLOR0A0),
                gx::GxColor {
                    r: (mesh.color >> 24) as u8,
                    g: (mesh.color >> 16) as u8,
                    b: (mesh.color >> 8) as u8,
                    a: 255,
                },
            );
            gx::set_tev_order(
                gx::GX_TEVSTAGE0,
                gx::GX_TEXCOORDNULL as u8,
                gx::GX_TEXMAP_NULL,
                gx::GX_COLOR0A0,
            );
            gx::set_tev_op(gx::GX_TEVSTAGE0, gx::GX_PASSCLR);
        }
        gx::clear_vtx_desc();
        gx::set_vtx_desc(gx::GX_VA_POS, w);
        gx::set_vtx_desc(gx::GX_VA_NRM, w);
        gx::set_vtx_desc(gx::GX_VA_TEX0, w);
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT0,
            u32::from(gx::GX_VA_POS),
            gx::GX_POS_XYZ,
            gx::GX_S16,
            mesh.pos_frac as u32,
        );
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT0,
            u32::from(gx::GX_VA_NRM),
            gx::GX_NRM_XYZ,
            gx::GX_S8,
            0,
        );
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT0,
            u32::from(gx::GX_VA_TEX0),
            gx::GX_TEX_ST,
            gx::GX_S16,
            mesh.st_frac as u32,
        );
        gx::set_array(u32::from(gx::GX_VA_POS), pack.as_ptr() as *mut c_void, 6);
        gx::set_array(
            u32::from(gx::GX_VA_NRM),
            pack[mesh.pack_nrm as usize..].as_ptr() as *mut c_void,
            3,
        );
        gx::set_array(
            u32::from(gx::GX_VA_TEX0),
            pack[mesh.pack_st as usize..].as_ptr() as *mut c_void,
            4,
        );
    }
}

fn draw_mesh_lod(mesh: &MiiMesh, tex: Option<&gx::GxTexObj>, lod: usize) {
    if mesh.count == 0 {
        return;
    }
    let Some(dl) = mesh.display_list(lod) else {
        return;
    };
    part_state(mesh, tex, gx::GX_TEXMAP0);
    // SAFETY: `dl` is 32-byte aligned, flushed, and valid for `dl.len()` bytes.
    unsafe {
        gx::call_disp_list(dl.as_ptr() as *mut c_void, dl.len() as u32);
    }
}

#[inline]
fn draw_mesh(mesh: &MiiMesh, tex: Option<&gx::GxTexObj>) {
    draw_mesh_lod(mesh, tex, 0);
}

fn setup(view: &Mtx) {
    let mut light = gx::GxLightObj::default();
    let pos = GuVector {
        x: -900.0,
        y: 1100.0,
        z: 1400.0,
    };
    let mut vpos = GuVector {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    // SAFETY: GX must be initialized by the caller on PowerPC.
    unsafe {
        gx::inv_vtx_cache();
        if TEX_FREED.swap(false, Ordering::Relaxed) {
            gx::invalidate_tex_all();
        }
        ogc_gu::vec_multiply(view, &pos, &mut vpos);
        gx::init_light_pos(&mut light, vpos.x, vpos.y, vpos.z);
        gx::init_light_color(
            &mut light,
            gx::GxColor {
                r: 170,
                g: 170,
                b: 170,
                a: 255,
            },
        );
        gx::init_light_attn(&mut light, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        gx::load_light_obj(&light, gx::GX_LIGHT0);
        gx::set_num_chans(1);
        gx::set_chan_ctrl(
            i32::from(gx::GX_COLOR0),
            gx::GX_ENABLE,
            gx::GX_SRC_REG,
            gx::GX_SRC_REG,
            gx::GX_LIGHT0 as u8,
            gx::GX_DF_CLAMP,
            gx::GX_AF_NONE,
        );
        gx::set_chan_ctrl(
            i32::from(gx::GX_ALPHA0),
            gx::GX_DISABLE,
            gx::GX_SRC_REG,
            gx::GX_SRC_REG,
            gx::GX_LIGHTNULL as u8,
            gx::GX_DF_NONE,
            gx::GX_AF_NONE,
        );
        gx::set_chan_amb_color(
            i32::from(gx::GX_COLOR0A0),
            gx::GxColor {
                r: 112,
                g: 112,
                b: 112,
                a: 255,
            },
        );
        gx::set_num_tex_gens(1);
        gx::set_tex_coord_gen(
            gx::GX_TEXCOORD0,
            gx::GX_TG_MTX2X4,
            gx::GX_TG_TEX0,
            gx::GX_IDENTITY,
        );
        gx::set_num_tev_stages(1);
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::set_z_comp_loc(gx::GX_FALSE);
        gx::set_blend_mode(
            gx::GX_BM_BLEND,
            gx::GX_BL_SRCALPHA,
            gx::GX_BL_INVSRCALPHA,
            gx::GX_LO_CLEAR,
        );
        gx::set_alpha_compare(gx::GX_GREATER, 0, gxs::GX_AOP_AND, gx::GX_ALWAYS, 0);
        gx::set_cull_mode(gx::GX_CULL_BACK);
        gx::set_current_mtx(gx::GX_PNMTX0);
    }
}

fn record_part(mesh: &MiiMesh, tex: Option<&gx::GxTexObj>, texmap: u32, lod: usize) {
    if mesh.count == 0 {
        return;
    }
    let Some(d) = mesh.display_list(lod) else {
        return;
    };
    let w = if mesh.nverts < 256 { 1 } else { 2 };
    part_state(mesh, tex, texmap);

    let mut at = 0usize;
    while at + 3 <= d.len()
        && (d[at] == (gx::GX_TRIANGLESTRIP | gx::GX_VTXFMT0)
            || d[at] == (gx::GX_TRIANGLES | gx::GX_VTXFMT0))
    {
        let n = u16::from_be_bytes([d[at + 1], d[at + 2]]);
        let mut c = at + 3;
        // SAFETY: Display list recording is active and indices are in range of `mesh.pack`.
        unsafe {
            gx::begin(d[at] & 0xF8, gx::GX_VTXFMT0, n);
            for _ in 0..n {
                if w == 1 {
                    gx::position1x8(d[c]);
                    gx::normal1x8(d[c + 1]);
                    gx::tex_coord1x8(d[c + 2]);
                    c += 3;
                } else {
                    gx::position1x16(u16::from_be_bytes([d[c], d[c + 1]]));
                    gx::normal1x16(u16::from_be_bytes([d[c + 2], d[c + 3]]));
                    gx::tex_coord1x16(u16::from_be_bytes([d[c + 4], d[c + 5]]));
                    c += 6;
                }
            }
            gx::end();
        }
        at = c;
    }
}

fn record_list(cap: usize, f: impl FnOnce()) -> Option<AlignedBuf> {
    let mut buf = AlignedBuf::new_zeroed(cap).ok()?;
    // SAFETY: `buf` is 32-byte aligned and valid for `buf.len()` bytes during display-list recording.
    let got = unsafe {
        dc_invalidate_range(buf.as_ptr().cast(), buf.len() as u32);
        gx::begin_disp_list(buf.as_mut_ptr().cast(), buf.len() as u32);
        f();
        gx::end_disp_list()
    } as usize;
    if got == 0 || got > buf.len() {
        return None;
    }
    // SAFETY: GP wrote `got` bytes directly beneath the CPU data cache.
    unsafe {
        dc_invalidate_range(buf.as_ptr().cast(), got as u32);
    }
    AlignedBuf::copy_padded(&buf[..got]).ok()
}

const HEAD_OPAQUE: [usize; 6] = [
    MII_PART_BEARD,
    MII_PART_NOSE,
    MII_PART_FOREHEAD,
    MII_PART_HAIR,
    MII_PART_CAP,
    MII_PART_FACELINE,
];

fn compile_head(model: &MiiModel, lod: usize) -> Option<[AlignedBuf; 2]> {
    let mut cap = 1024usize;
    for p in &model.part[..crate::model::MII_HEAD_PARTS] {
        cap += 256 + p.count * 6;
    }
    cap = (cap + 31) & !31;

    let dl0 = record_list(cap, || {
        gx::set_current_mtx(gx::GX_PNMTX0);
        for &part_idx in &HEAD_OPAQUE {
            let p = &model.part[part_idx];
            if part_idx == MII_PART_FOREHEAD && lod > 0 {
                gx::set_current_mtx(gxs::GX_PNMTX1);
                record_part(p, None, gx::GX_TEXMAP0, lod);
                gx::set_current_mtx(gx::GX_PNMTX0);
                continue;
            }
            let tex_obj = if p.tex >= 0 && (p.tex as usize) < MII_TEX_COUNT {
                Some(&model.tex[p.tex as usize].obj)
            } else {
                None
            };
            record_part(p, tex_obj, gx::GX_TEXMAP0, lod);
        }
    })?;

    let dl1 = record_list(cap, || {
        if model.part[MII_PART_NOSELINE].count > 0 {
            record_part(
                &model.part[MII_PART_NOSELINE],
                Some(&model.tex[MII_TEX_NOSELINE].obj),
                gx::GX_TEXMAP0,
                lod,
            );
        }
        if model.part[MII_PART_GLASS].count > 0 {
            // SAFETY: Display list recording is active.
            unsafe { gx::set_cull_mode(gx::GX_CULL_NONE) };
            record_part(
                &model.part[MII_PART_GLASS],
                Some(&model.tex[MII_TEX_GLASS].obj),
                gx::GX_TEXMAP0,
                lod,
            );
        }
    })?;

    Some([dl0, dl1])
}

fn head_mtx(view: &Mtx, head: &Mtx, level: usize) {
    load_to(view, head, gx::GX_PNMTX0);
    if level == 0 {
        return;
    }
    let tol = HEAD_TOL[level - 1];
    let k = 1.0 - tol / 30.0;
    let mut in_m: Mtx = [[0.0; 4]; 3];
    // SAFETY: `in_m` is a valid `Mtx`.
    unsafe {
        ogc_gu::mtx_scale(&mut in_m, k, k, k);
        ogc_gu::mtx_trans_apply(&in_m, &mut in_m, 0.0, 35.0 * (1.0 - k), 0.0);
    }
    let t = mtx_mul(head, &in_m);
    load_to(view, &t, gxs::GX_PNMTX1);

    let mut mv = mtx_mul(view, head);
    let mut inv: Mtx = [[0.0; 4]; 3];
    let mut nrm: Mtx = [[0.0; 4]; 3];
    // SAFETY: `mv`, `inv`, and `nrm` are valid `Mtx` pointers.
    unsafe {
        if ogc_gu::mtx_inverse(&mv, &mut inv) != 0 {
            ogc_gu::mtx_transpose(&inv, &mut nrm);
        } else {
            nrm = mv;
        }
        mv[2][3] += 1.2 * tol;
        gx::load_pos_mtx_imm(&mv, gxs::GX_PNMTX2);
        gx::load_nrm_mtx_imm(&nrm, gxs::GX_PNMTX2);
    }
}

fn draw_head(model: &MiiModel, mut expression: i32, view: &Mtx, head: &Mtx, lod: i32) {
    const TRANSLUCENT: [usize; 3] = [MII_PART_MASK, MII_PART_NOSELINE, MII_PART_GLASS];

    let built = model.part[MII_PART_FACELINE].lods;
    let level = if lod > 0 && built > 0 {
        (lod as usize).min(built)
    } else {
        0
    };
    if expression < 0
        || (expression as usize) >= MII_EXPR_COUNT
        || !model.mask[expression as usize].has_gx()
    {
        expression = MII_EXPR_NORMAL as i32;
    }
    let expr = expression as usize;
    head_mtx(view, head, level);

    if model.mask[expr].has_gx() {
        let compiled = {
            let mut sc = model.scratch.lock();
            if sc.head_dl[level][0].is_none()
                && let Some([d0, d1]) = compile_head(model, level)
            {
                sc.head_dl[level][0] = Some(d0);
                sc.head_dl[level][1] = Some(d1);
            }
            sc.head_dl[level][0].is_some()
        };
        if compiled {
            let sc = model.scratch.lock();
            let d0 = sc.head_dl[level][0].as_ref().unwrap();
            let d1 = sc.head_dl[level][1].as_ref().unwrap();
            // SAFETY: `d0` and `d1` are 32-byte aligned, flushed display lists.
            unsafe {
                gx::call_disp_list(d0.as_ptr() as *mut c_void, d0.len() as u32);
                gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_FALSE);
                if level > 0 {
                    gx::set_current_mtx(gxs::GX_PNMTX2);
                }
            }
            draw_mesh_lod(
                &model.part[MII_PART_MASK],
                Some(&model.mask[expr].obj),
                level,
            );
            // SAFETY: `d1` is valid and `set_*` restore GX state for subsequent draws.
            unsafe {
                gx::call_disp_list(d1.as_ptr() as *mut c_void, d1.len() as u32);
                gx::set_cull_mode(gx::GX_CULL_BACK);
                gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
                gx::set_current_mtx(gx::GX_PNMTX0);
                gx::clear_vtx_desc();
            }
            return;
        }
    }

    for &part_idx in &HEAD_OPAQUE {
        let p = &model.part[part_idx];
        if part_idx == MII_PART_FOREHEAD && level > 0 {
            gx::set_current_mtx(gxs::GX_PNMTX1);
            draw_mesh_lod(p, None, level);
            gx::set_current_mtx(gx::GX_PNMTX0);
            continue;
        }
        let tex_obj = if p.tex >= 0 && (p.tex as usize) < MII_TEX_COUNT {
            Some(&model.tex[p.tex as usize].obj)
        } else {
            None
        };
        draw_mesh_lod(p, tex_obj, level);
    }

    // SAFETY: GX state configured by `setup`.
    unsafe {
        if level > 0 {
            gx::set_current_mtx(gxs::GX_PNMTX2);
        }
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_FALSE);
    }
    for &part_idx in &TRANSLUCENT {
        let p = &model.part[part_idx];
        if p.count == 0 {
            continue;
        }
        if part_idx == MII_PART_MASK && !model.mask[expr].has_gx() {
            continue;
        }
        if part_idx == MII_PART_GLASS {
            // SAFETY: GX state configured.
            unsafe { gx::set_cull_mode(gx::GX_CULL_NONE) };
        }
        let tex_obj = if part_idx == MII_PART_MASK {
            &model.mask[expr].obj
        } else {
            &model.tex[p.tex as usize].obj
        };
        draw_mesh_lod(p, Some(tex_obj), level);
    }
    // SAFETY: Restores standard culling, Z mode, and matrix index.
    unsafe {
        gx::set_cull_mode(gx::GX_CULL_BACK);
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::set_current_mtx(gx::GX_PNMTX0);
    }
}

fn draw_shadow(model: &MiiModel, pose: &MiiPose, view: &Mtx, root: &Mtx) {
    const CORNER: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let Some(body) = model.body.as_deref() else {
        return;
    };
    let Some(sm) = mii_body_shadow(model, Some(pose)) else {
        return;
    };
    let m = mtx_mul(view, &mtx_mul(root, &sm));
    let mut tex = gx::GxTexObj::default();
    let shadow_bytes = body.shadow_tex.gx_bytes();

    // SAFETY: `shadow_bytes` is 32-byte aligned I8 texture data that outlives the draw call.
    unsafe {
        gx::load_pos_mtx_imm(&m, gx::GX_PNMTX0);
        gx::set_current_mtx(gx::GX_PNMTX0);
        gx::init_tex_obj(
            &mut tex,
            shadow_bytes.as_ptr() as *mut c_void,
            gx::GxTexObjInit {
                wd: body.shadow_tex.w,
                ht: body.shadow_tex.h,
                fmt: gx::GX_TF_I8,
                wrap_s: gxs::GX_CLAMP,
                wrap_t: gxs::GX_CLAMP,
                mipmap: gx::GX_FALSE,
            },
        );
        gx::init_tex_obj_lod(
            &mut tex,
            gx::GxTexObjLod {
                minfilt: gx::GX_LINEAR,
                magfilt: gx::GX_LINEAR,
                minlod: 0.0,
                maxlod: 0.0,
                lodbias: 0.0,
                biasclamp: gx::GX_FALSE,
                edgelod: gx::GX_FALSE,
                maxaniso: gx::GX_ANISO_1,
            },
        );
        let _ = gx::load_tex_obj(&mut tex, gx::GX_TEXMAP0 as u8);
        gx::set_num_tex_gens(1);
        gx::set_tex_coord_gen(
            gx::GX_TEXCOORD0,
            gx::GX_TG_MTX2X4,
            gx::GX_TG_TEX0,
            gx::GX_IDENTITY,
        );
        gx::set_tev_color(
            gx::GX_TEVREG0,
            gx::GxColor {
                r: body.shadow_rgb[0],
                g: body.shadow_rgb[1],
                b: body.shadow_rgb[2],
                a: 255,
            },
        );
        gx::set_tev_order(
            gx::GX_TEVSTAGE0,
            gx::GX_TEXCOORD0 as u8,
            gx::GX_TEXMAP0,
            gx::GX_COLORNULL,
        );
        gx::set_tev_color_in(
            gx::GX_TEVSTAGE0,
            gx::GX_CC_ZERO,
            gx::GX_CC_ZERO,
            gx::GX_CC_ZERO,
            gx::GX_CC_C0,
        );
        gx::set_tev_color_op(
            gx::GX_TEVSTAGE0,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
        gx::set_tev_alpha_in(
            gx::GX_TEVSTAGE0,
            gx::GX_CA_ZERO,
            gx::GX_CA_ZERO,
            gx::GX_CA_ZERO,
            gx::GX_CA_TEXA,
        );
        gx::set_tev_alpha_op(
            gx::GX_TEVSTAGE0,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_FALSE);
        gx::set_cull_mode(gx::GX_CULL_NONE);
        gx::clear_vtx_desc();
        gx::set_vtx_desc(gx::GX_VA_POS, gx::GX_DIRECT);
        gx::set_vtx_desc(gx::GX_VA_TEX0, gx::GX_DIRECT);
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT1,
            u32::from(gx::GX_VA_POS),
            gx::GX_POS_XYZ,
            gx::GX_F32,
            0,
        );
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT1,
            u32::from(gx::GX_VA_TEX0),
            gx::GX_TEX_ST,
            gx::GX_F32,
            0,
        );
        gx::begin(gx::GX_QUADS, gx::GX_VTXFMT1, 4);
        for c in &CORNER {
            gx::position3f32(c[0], 0.0, c[1]);
            gx::tex_coord2f32((c[0] + 1.0) * 0.5, (c[1] + 1.0) * 0.5);
        }
        gx::end();
        gx::set_cull_mode(gx::GX_CULL_BACK);
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::clear_vtx_desc();
    }
}

#[inline]
fn write_mtx34_be(dst: &mut [u8], m: &[[f32; 4]; 3]) {
    let mut off = 0usize;
    for row in m {
        for &val in row {
            dst[off..off + 4].copy_from_slice(&val.to_be_bytes());
            off += 4;
        }
    }
}

#[inline]
fn write_mtx33_be(dst: &mut [u8], m: &[[f32; 3]; 3]) {
    let mut off = 0usize;
    for row in m {
        for &val in row {
            dst[off..off + 4].copy_from_slice(&val.to_be_bytes());
            off += 4;
        }
    }
}

fn draw_body(model: &MiiModel, pose: &MiiPose, view: &Mtx, root: &Mtx) {
    let Some(body) = model.body.as_deref() else {
        return;
    };
    let env = body.env.is_present();

    let (head_local, pp_ptr, pn_ptr, pe_ptr) = {
        let mut sc = model.scratch.lock();
        let pal_slot = sc.pal_next;
        sc.pal_next = (pal_slot + 1) % MII_PALETTES;
        let pal_size = sc.pal_size;

        if !pose.reuse || !sc.posed {
            let mut bw = vec![[[0.0f32; 4]; 3]; body.nbones];
            mii_body_world(model, Some(pose), &mut bw);
            for i in 0..body.nbones {
                let mut bp: Mtx = [[0.0; 4]; 3];
                let s = model.bone_scale[i];
                // SAFETY: `bw[i]` and `bp` are valid `Mtx` pointers.
                unsafe {
                    ogc_gu::mtx_apply_scale(&bw[i], &mut bp, s[0], s[1], s[2]);
                }
                sc.last_pm[i] = bp;
                sc.last_w[i] = bw[i];
            }
            let b = body.bone[body.head].bind_rot;
            let mut bt: Mtx = [[0.0; 4]; 3];
            for i in 0..3 {
                for j in 0..3 {
                    bt[i][j] = b[j][i];
                }
            }
            sc.last_head = mtx_mul(&sc.last_w[body.head], &bt);
            sc.posed = true;
        }

        let mv = mtx_mul(view, root);
        let mut inv: Mtx = [[0.0; 4]; 3];
        let mut nmv: Mtx = [[0.0; 4]; 3];
        // SAFETY: `mv`, `inv`, and `nmv` are valid `Mtx` pointers.
        unsafe {
            if ogc_gu::mtx_inverse(&mv, &mut inv) != 0 {
                ogc_gu::mtx_transpose(&inv, &mut nmv);
            } else {
                nmv = mv;
            }
        }

        let base = pal_size * pal_slot;
        let pp_off = base * 48;
        let pn_off = base * 36;
        let pp_len = pal_size * 48;
        let pn_len = pal_size * 36;

        // Ensure aligned palette backing buffers exist and zero-initialize lines for DMA.
        let pp_buf = sc.pal_pos_aligned.as_mut().expect("pal_pos_aligned");
        // SAFETY: `pp_buf` slice is 32-byte aligned and `pp_len` is a multiple of 32.
        unsafe { dc_zero_range(pp_buf[pp_off..].as_mut_ptr().cast(), pp_len as u32) };
        let pn_buf = sc.pal_nrm_aligned.as_mut().expect("pal_nrm_aligned");
        // SAFETY: `pn_buf` slice is 32-byte aligned and `pn_len` is a multiple of 32.
        unsafe { dc_zero_range(pn_buf[pn_off..].as_mut_ptr().cast(), pn_len as u32) };
        if env {
            let pe_buf = sc.pal_env_aligned.as_mut().expect("pal_env_aligned");
            // SAFETY: `pe_buf` slice is 32-byte aligned and `pp_len` is a multiple of 32.
            unsafe { dc_zero_range(pe_buf[pp_off..].as_mut_ptr().cast(), pp_len as u32) };
        }

        let mut tmp_pos = vec![[[0.0f32; 4]; 3]; body.nmatrices];
        let mut tmp_nrm = vec![[[0.0f32; 3]; 3]; body.nmatrices];
        let mut tmp_env = vec![[[0.0f32; 4]; 3]; body.nmatrices];

        for id in 0..body.nmatrices {
            let bone = body.matrix_bone[id];
            let (p_m, t) = if bone < 0 {
                (mv, nmv)
            } else {
                let bi = bone as usize;
                (mtx_mul(&mv, &sc.last_pm[bi]), mtx_mul(&nmv, &sc.last_w[bi]))
            };
            tmp_pos[id] = p_m;
            for i in 0..3 {
                tmp_nrm[id][i] = [t[i][0], t[i][1], t[i][2]];
            }
            if env {
                for i in 0..2 {
                    let l = libm::sqrtf(t[i][0] * t[i][0] + t[i][1] * t[i][1] + t[i][2] * t[i][2]);
                    let h = if l > 0.0 {
                        (if i != 0 { -0.5 } else { 0.5 }) / l
                    } else {
                        0.0
                    };
                    for j in 0..3 {
                        tmp_env[id][i][j] = t[i][j] * h;
                    }
                    tmp_env[id][i][3] = 0.5;
                }
            }
        }

        {
            let pp_buf = sc.pal_pos_aligned.as_mut().unwrap();
            for (id, m) in tmp_pos.iter().enumerate() {
                write_mtx34_be(&mut pp_buf[pp_off + id * 48..], m);
            }
            // SAFETY: Flushes palette slice to RAM for GX.
            unsafe { dc_flush_range(pp_buf[pp_off..].as_ptr().cast(), pp_len as u32) };
        }
        {
            let pn_buf = sc.pal_nrm_aligned.as_mut().unwrap();
            for (id, m) in tmp_nrm.iter().enumerate() {
                write_mtx33_be(&mut pn_buf[pn_off + id * 36..], m);
            }
            // SAFETY: Flushes palette slice to RAM for GX.
            unsafe { dc_flush_range(pn_buf[pn_off..].as_ptr().cast(), pn_len as u32) };
        }
        if env {
            let pe_buf = sc.pal_env_aligned.as_mut().unwrap();
            for (id, m) in tmp_env.iter().enumerate() {
                write_mtx34_be(&mut pe_buf[pp_off + id * 48..], m);
            }
            // SAFETY: Flushes palette slice to RAM for GX.
            unsafe { dc_flush_range(pe_buf[pp_off..].as_ptr().cast(), pp_len as u32) };
        }

        let pp_ptr = sc.pal_pos_aligned.as_ref().unwrap()[pp_off..].as_ptr() as *mut c_void;
        let pn_ptr = sc.pal_nrm_aligned.as_ref().unwrap()[pn_off..].as_ptr() as *mut c_void;
        let pe_ptr = if env {
            sc.pal_env_aligned.as_ref().unwrap()[pp_off..].as_ptr() as *mut c_void
        } else {
            pp_ptr
        };
        (sc.last_head, pp_ptr, pn_ptr, pe_ptr)
    };

    let mut tex = gx::GxTexObj::default();
    // SAFETY: Matrix palette pointers are 32-byte aligned and flushed in a 4-slot ring.
    unsafe {
        gx::set_array(gx::GX_POSMTXARRAY as u32, pp_ptr, 48);
        gx::set_array(gx::GX_NRMMTXARRAY as u32, pn_ptr, 36);
        gx::set_array(gx::GX_TEXMTXARRAY as u32, pe_ptr, 48);
        gx::inv_vtx_cache();

        if env {
            let env_bytes = body.env.gx_bytes();
            gx::init_tex_obj(
                &mut tex,
                env_bytes.as_ptr() as *mut c_void,
                gx::GxTexObjInit {
                    wd: body.env.w,
                    ht: body.env.h,
                    fmt: gx::GX_TF_I8,
                    wrap_s: gxs::GX_CLAMP,
                    wrap_t: gxs::GX_CLAMP,
                    mipmap: gx::GX_FALSE,
                },
            );
            gx::init_tex_obj_lod(
                &mut tex,
                gx::GxTexObjLod {
                    minfilt: gx::GX_LINEAR,
                    magfilt: gx::GX_LINEAR,
                    minlod: 0.0,
                    maxlod: 0.0,
                    lodbias: 0.0,
                    biasclamp: gx::GX_FALSE,
                    edgelod: gx::GX_FALSE,
                    maxaniso: gx::GX_ANISO_1,
                },
            );
            let _ = gx::load_tex_obj(&mut tex, gx::GX_TEXMAP0 as u8);
            gx::set_num_tex_gens(1);
            gx::set_tex_coord_gen(
                gx::GX_TEXCOORD0,
                gx::GX_TG_MTX2X4,
                gx::GX_TG_NRM,
                gxs::GX_TEXMTX0,
            );
            gx::set_tev_order(
                gx::GX_TEVSTAGE0,
                gx::GX_TEXCOORD0 as u8,
                gx::GX_TEXMAP0,
                gx::GX_COLORNULL,
            );
            gx::set_tev_color_in(
                gx::GX_TEVSTAGE0,
                gx::GX_CC_ZERO,
                gx::GX_CC_TEXC,
                gx::GX_CC_TEXC,
                gx::GX_CC_C0,
            );
            gx::set_tev_color_op(
                gx::GX_TEVSTAGE0,
                gx::GX_TEV_ADD,
                gx::GX_TB_ZERO,
                gx::GX_CS_SCALE_1,
                gx::GX_TRUE,
                gx::GX_TEVPREV,
            );
            gx::set_tev_alpha_in(
                gx::GX_TEVSTAGE0,
                gx::GX_CA_ZERO,
                gx::GX_CA_ZERO,
                gx::GX_CA_ZERO,
                gx::GX_CA_A0,
            );
            gx::set_tev_alpha_op(
                gx::GX_TEVSTAGE0,
                gx::GX_TEV_ADD,
                gx::GX_TB_ZERO,
                gx::GX_CS_SCALE_1,
                gx::GX_TRUE,
                gx::GX_TEVPREV,
            );
        } else {
            gx::set_num_tex_gens(0);
            gx::set_tev_order(
                gx::GX_TEVSTAGE0,
                gx::GX_TEXCOORDNULL as u8,
                gx::GX_TEXMAP_NULL,
                gx::GX_COLOR0A0,
            );
            gx::set_tev_op(gx::GX_TEVSTAGE0, gx::GX_PASSCLR);
        }

        let lod_idx = if pose.lod > 0 && (pose.lod as usize) <= body.nlods {
            Some(pose.lod as usize - 1)
        } else {
            None
        };

        for k in 0..body.nobjs {
            let o = &body.obj[k];
            let pa = &body.pos_array[o.pos];
            let na = &body.nrm_array[o.nrm];
            let col = if o.mesh != 0 {
                model.pants
            } else {
                model.shirt
            };
            let gcol = gx::GxColor {
                r: (col >> 24) as u8,
                g: (col >> 16) as u8,
                b: (col >> 8) as u8,
                a: 255,
            };
            if env {
                gx::set_tev_color(gx::GX_TEVREG0, gcol);
            } else {
                gx::set_chan_mat_color(i32::from(gx::GX_COLOR0A0), gcol);
            }
            gx::clear_vtx_desc();
            gx::set_vtx_desc(gx::GX_VA_PTNMTXIDX, gx::GX_DIRECT);
            for i in 0..8 {
                if ((o.vcd >> (1 + i)) & 1) != 0 {
                    gx::set_vtx_desc(gx::GX_VA_TEX0MTXIDX + i, gx::GX_DIRECT);
                }
            }
            gx::set_vtx_desc(
                gx::GX_VA_POS,
                if ((o.vcd >> 9) & 3) == 2 {
                    gx::GX_INDEX8
                } else {
                    gx::GX_INDEX16
                },
            );
            gx::set_vtx_desc(
                gx::GX_VA_NRM,
                if ((o.vcd >> 11) & 3) == 2 {
                    gx::GX_INDEX8
                } else {
                    gx::GX_INDEX16
                },
            );
            gx::set_vtx_attr_fmt(
                gx::GX_VTXFMT1,
                u32::from(gx::GX_VA_POS),
                gx::GX_POS_XYZ,
                u32::from(pa.fmt),
                u32::from(pa.frac),
            );
            gx::set_vtx_attr_fmt(
                gx::GX_VTXFMT1,
                u32::from(gx::GX_VA_NRM),
                gx::GX_NRM_XYZ,
                u32::from(na.fmt),
                0,
            );
            gx::set_array(
                u32::from(gx::GX_VA_POS),
                pa.gx_bytes().as_ptr() as *mut c_void,
                pa.stride as u8,
            );
            gx::set_array(
                u32::from(gx::GX_VA_NRM),
                na.gx_bytes().as_ptr() as *mut c_void,
                na.stride as u8,
            );
            let dl = lod_idx
                .and_then(|li| body.lod[li].dl_bytes(k))
                .unwrap_or_else(|| o.dl_bytes());
            gx::call_disp_list(dl.as_ptr() as *mut c_void, dl.len() as u32);
        }

        gx::set_num_tex_gens(1);
        gx::set_tex_coord_gen(
            gx::GX_TEXCOORD0,
            gx::GX_TG_MTX2X4,
            gx::GX_TG_TEX0,
            gx::GX_IDENTITY,
        );
        gx::set_current_mtx(gx::GX_PNMTX0);
    }

    let mut head = mtx_mul(root, &head_local);
    head = mtx_mul(&head, &mtx_rot(b'y', pose.head_yaw));
    head = mtx_mul(&head, &mtx_rot(b'x', -pose.head_pitch));
    head = mtx_mul(&head, &mtx_rot(b'z', pose.head_roll));
    draw_head(model, pose.expression, view, &head, pose.lod);

    if pose.shadow {
        draw_shadow(model, pose, view, root);
    }
}

/// Draws `model` posed by `pose` into the active GX scene (`view`, optional `place`).
pub fn mii_draw(model: &MiiModel, pose: Option<&MiiPose>, view: &Mtx, place: Option<&Mtx>) {
    if model.part[MII_PART_FACELINE].count == 0 {
        return;
    }
    let still = MiiPose::default();
    let pose = pose.unwrap_or(&still);

    setup(view);
    let mut root = place.copied().unwrap_or_else(mtx_identity);
    root = mtx_mul(&root, &mtx_rot(b'y', pose.yaw));
    root = mtx_mul(&root, &mtx_trans(0.0, pose.bob, 0.0));

    if pose.head_only {
        draw_head(model, pose.expression, view, &root, pose.lod);
        return;
    }
    if model.body.is_some() {
        draw_body(model, pose, view, &root);
        return;
    }

    let sx = model.body_scale[0];
    let sy = model.body_scale[1];

    for (side, swing) in pose.leg_swing.iter().copied().enumerate() {
        let x = if side != 0 {
            -model.hip[0]
        } else {
            model.hip[0]
        };
        let m = mtx_mul(&root, &mtx_trans(x, model.hip[1], 0.0));
        let m = mtx_mul(&m, &mtx_rot(b'x', swing));
        let s = mtx_scale(sx, sy, sx);
        let part = mtx_mul(&m, &s);
        load_mtx0(view, &part);
        draw_mesh(&model.part[crate::model::MII_BODY_LEG], None);

        let shoe_t = mtx_trans(0.0, -model.hip[1] + model.shoe[0] * sy, model.shoe[1]);
        let part = mtx_mul(&mtx_mul(&m, &shoe_t), &s);
        load_mtx0(view, &part);
        draw_mesh(&model.part[crate::model::MII_BODY_SHOE], None);
    }

    let part = mtx_mul(&root, &mtx_scale(sx, sy, sx));
    load_mtx0(view, &part);
    draw_mesh(&model.part[crate::model::MII_BODY_HIPS], None);

    let torso_s = mtx_scale(
        sx * (1.0 + 0.025 * pose.breathe),
        sy * (1.0 + 0.012 * pose.breathe),
        sx * (1.0 + 0.04 * pose.breathe),
    );
    load_mtx0(view, &mtx_mul(&root, &torso_s));
    draw_mesh(&model.part[crate::model::MII_BODY_TORSO], None);

    for side in 0..2 {
        let x = if side != 0 {
            -model.shoulder[0]
        } else {
            model.shoulder[0]
        };
        let raise = if side != 0 {
            -pose.arm_raise[side]
        } else {
            pose.arm_raise[side]
        };
        let mut m = mtx_mul(&root, &mtx_trans(x, model.shoulder[1], model.shoulder[2]));
        m = mtx_mul(
            &m,
            &mtx_rot(b'z', raise + if side != 0 { -0.12 } else { 0.12 }),
        );
        m = mtx_mul(&m, &mtx_rot(b'x', -pose.arm_swing[side]));
        let part = mtx_mul(&m, &mtx_scale(sx, sy, sx));
        load_mtx0(view, &part);
        draw_mesh(&model.part[crate::model::MII_BODY_ARM], None);

        let hs = (sx + sy) * 0.5;
        let hand_t = mtx_trans(0.0, -model.arm_len * sy, 0.0);
        let part = mtx_mul(&mtx_mul(&m, &hand_t), &mtx_scale(hs, hs, hs));
        load_mtx0(view, &part);
        draw_mesh(&model.part[crate::model::MII_BODY_HAND], None);
    }

    let neck_part = mtx_mul(&root, &mtx_trans(0.0, model.head_y - 2.0, 0.0));
    load_mtx0(view, &neck_part);
    draw_mesh(&model.part[crate::model::MII_BODY_NECK], None);

    let mut head = mtx_mul(&root, &mtx_trans(0.0, model.head_y, 0.0));
    head = mtx_mul(&head, &mtx_rot(b'y', pose.head_yaw));
    head = mtx_mul(&head, &mtx_rot(b'x', -pose.head_pitch));
    head = mtx_mul(&head, &mtx_rot(b'z', pose.head_roll));
    draw_head(model, pose.expression, view, &head, pose.lod);
}

fn frame(model: &MiiModel, pose: &MiiPose, aspect: f32, margin: f32) -> (GuVector, GuVector) {
    let t = libm::tanf(20.0 * PI / 360.0);
    let (top, half) = model.bounds(pose.head_only);
    let need_h = top * (1.0 + 2.0 * margin) * 0.5;
    let need_w = half * (1.0 + 2.0 * margin) / aspect;
    let target = GuVector {
        x: 0.0,
        y: top * 0.5,
        z: 0.0,
    };
    let mut eye = target;
    eye.z = need_h.max(need_w) / t;
    (eye, target)
}

/// Computes framing perspective projection `proj` and camera matrix `view` for `model`.
pub fn mii_view(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    aspect: f32,
    margin: f32,
    proj: &mut Mtx44,
    view: &mut Mtx,
) -> MiiResult<()> {
    if aspect.partial_cmp(&0.0) != Some(core::cmp::Ordering::Greater) {
        return Err(MiiError::Arg);
    }
    let still = MiiPose::default();
    let pose = pose.unwrap_or(&still);
    let (eye, target) = frame(model, pose, aspect, margin);
    let up = GuVector {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    let (top, half) = model.bounds(pose.head_only);
    let r = top + half;
    let near = (eye.z - r).max(1.0);
    // SAFETY: `proj`, `view`, `eye`, `up`, and `target` are valid stack/caller pointers.
    unsafe {
        ogc_gu::perspective(proj, 20.0, aspect, near, eye.z + r);
        ogc_gu::look_at(view, &eye, &up, &target);
    }
    Ok(())
}

/// Computes how many pixels tall `model` appears on screen for `view`, `place`, `proj`, and `viewport_h`.
pub fn mii_pixels_tall(
    model: &MiiModel,
    view: &Mtx,
    place: Option<&Mtx>,
    proj: &Mtx44,
    viewport_h: f32,
) -> f32 {
    let (top, _) = model.bounds(false);
    let mut at = [0.0f32; 3];
    let up = if let Some(pl) = place {
        for i in 0..3 {
            at[i] = pl[i][1] * top * 0.5 + pl[i][3];
        }
        libm::sqrtf(pl[0][1] * pl[0][1] + pl[1][1] * pl[1][1] + pl[2][1] * pl[2][1])
    } else {
        at[1] = top * 0.5;
        1.0
    };
    let z = -(view[2][0] * at[0] + view[2][1] * at[1] + view[2][2] * at[2] + view[2][3]);
    if z < 1.0 {
        1e9
    } else {
        top * up * proj[1][1] * viewport_h * 0.5 / z
    }
}

struct CaptureFrame {
    w: u16,
    h: u16,
    fovy: f32,
    eye: GuVector,
    target: GuVector,
    stretch_x: f32,
    bg: gx::GxColor,
    clear: gx::GxColor,
}

fn capture_impl(
    model: &MiiModel,
    pose: &MiiPose,
    fx: Option<&MiiFxState>,
    frame: CaptureFrame,
    dst: &mut [u8],
) -> MiiResult<()> {
    let CaptureFrame {
        w,
        h,
        fovy,
        eye,
        target,
        stretch_x,
        bg,
        clear,
    } = frame;
    let ss: u16 = if 2 * w <= 640 && 2 * h <= 528 { 2 } else { 1 };
    let ew = w * ss;
    let eh = h * ss;
    let needed = usize::from(w) * usize::from(h) * 4;
    if w == 0
        || h == 0
        || !w.is_multiple_of(4)
        || !h.is_multiple_of(4)
        || ew > 640
        || eh > 528
        || dst.len() < needed
        || !(dst.as_ptr() as usize).is_multiple_of(32)
    {
        return Err(MiiError::Arg);
    }

    let mut proj: Mtx44 = [[0.0; 4]; 4];
    let mut view: Mtx = [[0.0; 4]; 3];
    let up = GuVector {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    // SAFETY: `dst` is 32-byte aligned and large enough for `w * h * 4` RGBA8 bytes.
    unsafe {
        gx::set_pixel_fmt(gx::GX_PF_RGBA6_Z24, gx::GX_ZC_LINEAR);
        gx::pix_mode_sync();
        gx::set_copy_filter(
            gx::GX_FALSE,
            core::ptr::null(),
            gx::GX_FALSE,
            core::ptr::null(),
        );
        gx::set_viewport(0.0, 0.0, f32::from(ew), f32::from(eh), 0.0, 1.0);
        gx::set_scissor(0, 0, u32::from(ew), u32::from(eh));
        gx::set_color_update(gx::GX_TRUE);
        gx::set_alpha_update(gx::GX_TRUE);
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::set_copy_clear(bg, 0x00FF_FFFF);
        gx::set_tex_copy_src(0, 0, ew, eh);
        gx::set_tex_copy_dst(
            w,
            h,
            u32::from(gx::GX_TF_RGBA8),
            if ss > 1 { gx::GX_TRUE } else { gx::GX_FALSE },
        );
        gx::copy_tex(dst.as_mut_ptr().cast(), gx::GX_TRUE);
        gx::pix_mode_sync();

        ogc_gu::perspective(
            &mut proj,
            fovy,
            f32::from(w) * stretch_x / f32::from(h),
            10.0,
            4000.0,
        );
        gx::load_projection_mtx(&proj, gx::GX_PERSPECTIVE);
        ogc_gu::look_at(&mut view, &eye, &up, &target);

        gx::set_dst_alpha(gx::GX_TRUE, 255);
        mii_draw(model, Some(pose), &view, None);
        if let Some(fxs) = fx {
            mii_fx_draw(fxs, &view);
        }
        gx::set_dst_alpha(gx::GX_FALSE, 0);

        gx::set_copy_clear(clear, 0x00FF_FFFF);
        gx::set_tex_copy_src(0, 0, ew, eh);
        gx::set_tex_copy_dst(
            w,
            h,
            u32::from(gx::GX_TF_RGBA8),
            if ss > 1 { gx::GX_TRUE } else { gx::GX_FALSE },
        );
        dc_invalidate_range(dst.as_ptr().cast(), needed as u32);
        gx::copy_tex(dst.as_mut_ptr().cast(), gx::GX_TRUE);
        gx::pix_mode_sync();
        gx::set_pixel_fmt(gx::GX_PF_RGB8_Z24, gx::GX_ZC_LINEAR);
        gx::pix_mode_sync();
        gx::invalidate_tex_all();
    }
    Ok(())
}

/// Captures `model` at `(width, height)` into a 32-byte aligned
/// `GX_TF_RGBA8` buffer `dst`.
pub fn mii_capture(
    model: &MiiModel,
    pose: Option<&MiiPose>,
    size: (u16, u16),
    margin: f32,
    mut stretch_x: f32,
    clear: gx::GxColor,
    dst: &mut [u8],
) -> MiiResult<()> {
    let (w, h) = size;
    if w == 0 || h == 0 {
        return Err(MiiError::Arg);
    }
    let still = MiiPose::default();
    let pose = pose.unwrap_or(&still);
    if stretch_x <= 0.0 {
        stretch_x = 1.0;
    }
    let (eye, target) = frame(model, pose, f32::from(w) * stretch_x / f32::from(h), margin);
    capture_impl(
        model,
        pose,
        None,
        CaptureFrame {
            w,
            h,
            fovy: 20.0,
            eye,
            target,
            stretch_x,
            bg: gx::GxColor {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
            clear,
        },
        dst,
    )
}

/// Captures a `size x size` RFL-framed head icon into `dst`.
pub fn mii_icon(
    model: &MiiModel,
    expression: i32,
    size: u16,
    background: gx::GxColor,
    dst: &mut [u8],
) -> MiiResult<()> {
    mii_icon_fx(model, expression, None, size, background, dst)
}

/// Captures a `size x size` RFL-framed head icon with `fx` overlaid into `dst`.
pub fn mii_icon_fx(
    model: &MiiModel,
    expression: i32,
    fx: Option<&MiiFxState>,
    size: u16,
    background: gx::GxColor,
    dst: &mut [u8],
) -> MiiResult<()> {
    let pose = MiiPose {
        head_only: true,
        expression,
        ..MiiPose::default()
    };
    let eye = GuVector {
        x: 0.0,
        y: 34.5,
        z: 600.0,
    };
    let target = GuVector {
        x: 0.0,
        y: 34.5,
        z: 0.0,
    };
    let fovy = 2.0 * libm::atan2f(43.2, 500.0) * 180.0 / PI;
    capture_impl(
        model,
        &pose,
        fx,
        CaptureFrame {
            w: size,
            h: size,
            fovy,
            eye,
            target,
            stretch_x: 1.0,
            bg: background,
            clear: gx::GxColor {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
        },
        dst,
    )
}

// ---- GPU face mask generation (mii_model_make_faces) -----------------------

#[derive(Default)]
struct GxPart {
    data: Option<AlignedBuf>,
    obj: gx::GxTexObj,
}

fn gx_part_load(res: &MiiResource, arc: usize, idx: usize) -> MiiResult<GxPart> {
    let (fmt, w, h, _, _, pixels) = res.texture_raw(arc, idx)?;
    let gx_fmt = match fmt {
        0 => gx::GX_TF_I4,
        1 => gx::GX_TF_I8,
        2 => gx::GX_TF_IA4,
        3 => gx::GX_TF_IA8,
        5 => gx::GX_TF_RGB5A3,
        _ => return Err(MiiError::Format),
    };
    let buf = AlignedBuf::copy_padded(pixels)?;
    let mut obj = gx::GxTexObj::default();
    // SAFETY: `buf` is 32-byte aligned and flushed; `obj` lives alongside `buf` in `GxPart`.
    unsafe {
        gx::init_tex_obj(
            &mut obj,
            buf.as_ptr() as *mut c_void,
            gx::GxTexObjInit {
                wd: w,
                ht: h,
                fmt: gx_fmt,
                wrap_s: gxs::GX_CLAMP,
                wrap_t: gxs::GX_CLAMP,
                mipmap: gx::GX_FALSE,
            },
        );
        gx::init_tex_obj_filter_mode(&mut obj, gx::GX_LINEAR, gx::GX_LINEAR);
    }
    Ok(GxPart {
        data: Some(buf),
        obj,
    })
}

unsafe fn tev(stage: u8, swap: u8, color_inputs: [u8; 4], ad: u8, k: u8) {
    let [ca, cb, cc, cd] = color_inputs;
    unsafe {
        gx::set_tev_order(
            stage,
            gx::GX_TEXCOORD0 as u8,
            gx::GX_TEXMAP0,
            gx::GX_COLORNULL,
        );
        gx::set_tev_swap_mode(stage, gx::GX_TEV_SWAP0, swap);
        gx::set_tev_k_color_sel(stage, k);
        gx::set_tev_color_in(stage, ca, cb, cc, cd);
        gx::set_tev_color_op(
            stage,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
        gx::set_tev_alpha_in(stage, gx::GX_CA_ZERO, gx::GX_CA_ZERO, gx::GX_CA_ZERO, ad);
        gx::set_tev_alpha_op(
            stage,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
    }
}

#[inline]
fn kcolor(c: [f32; 3]) -> gx::GxColor {
    gx::GxColor {
        r: (c[0] * 255.0 + 0.5) as u8,
        g: (c[1] * 255.0 + 0.5) as u8,
        b: (c[2] * 255.0 + 0.5) as u8,
        a: 255,
    }
}

fn gpu_face(
    m: &crate::record::Mii,
    expr: usize,
    size: usize,
    tx: &mut [GxPart; 5],
    dst: &mut AlignedBuf,
) {
    const TX: f32 = 0.88961464;
    const TY: f32 = 0.9276675;

    let (parts, n) = face_layout(m, expr, size);
    let mut proj: Mtx44 = [[0.0; 4]; 4];
    let id = mtx_identity();
    let sz_f = size as f32;

    // SAFETY: Caller configured EFB RGBA6 mode and owns `tx` and `dst`.
    unsafe {
        ogc_gu::ortho(&mut proj, 0.0, sz_f, 0.0, sz_f, 0.0, 1.0);
        gx::load_projection_mtx(&proj, gx::GX_ORTHOGRAPHIC);
        gx::load_pos_mtx_imm(&id, gx::GX_PNMTX0);
        gx::set_current_mtx(gx::GX_PNMTX0);
        gx::set_viewport(0.0, 0.0, sz_f, sz_f, 0.0, 1.0);
        gx::set_scissor(0, 0, size as u32, size as u32);

        for q in parts[..n].iter().rev() {
            let g = &mut tx[q.tex_slot];
            if g.data.is_none() || q.w <= 0.0 || q.h <= 0.0 {
                continue;
            }
            let a = q.angle * PI / 180.0;
            let (ca, sa) = (libm::cosf(a), libm::sinf(a));
            let xo = match q.origin {
                PartOrigin::Center => -0.5,
                PartOrigin::Right => -1.0,
                PartOrigin::Left => 0.0,
            };

            let _ = gx::load_tex_obj(&mut g.obj, gx::GX_TEXMAP0 as u8);
            gx::set_tev_k_color(gxs::GX_KCOLOR0, kcolor(q.c0));
            gx::set_tev_k_color(gxs::GX_KCOLOR1, kcolor(q.c1));

            match q.kind {
                PartKind::Flat => {
                    gx::set_num_tev_stages(1);
                    tev(
                        gx::GX_TEVSTAGE0,
                        gx::GX_TEV_SWAP0,
                        [
                            gx::GX_CC_ZERO,
                            gx::GX_CC_KONST,
                            gx::GX_CC_TEXA,
                            gx::GX_CC_ZERO,
                        ],
                        gx::GX_CA_TEXA,
                        gxs::GX_TEV_KCSEL_K0,
                    );
                }
                PartKind::Eye | PartKind::Mouth => {
                    let is_eye = matches!(q.kind, PartKind::Eye);
                    let second = if is_eye {
                        gx::GX_TEV_SWAP3
                    } else {
                        gx::GX_TEV_SWAP2
                    };
                    let third = if is_eye {
                        gx::GX_TEV_SWAP2
                    } else {
                        gx::GX_TEV_SWAP3
                    };
                    gx::set_num_tev_stages(4);
                    tev(
                        gx::GX_TEVSTAGE0,
                        gx::GX_TEV_SWAP1,
                        [
                            gx::GX_CC_ZERO,
                            gx::GX_CC_KONST,
                            gx::GX_CC_TEXC,
                            gx::GX_CC_ZERO,
                        ],
                        gx::GX_CA_TEXA,
                        gxs::GX_TEV_KCSEL_K0,
                    );
                    tev(
                        gx::GX_TEVSTAGE1,
                        second,
                        [
                            gx::GX_CC_ZERO,
                            gx::GX_CC_KONST,
                            gx::GX_CC_TEXC,
                            gx::GX_CC_CPREV,
                        ],
                        gx::GX_CA_APREV,
                        gxs::GX_TEV_KCSEL_K1,
                    );
                    tev(
                        gx::GX_TEVSTAGE2,
                        third,
                        [
                            gx::GX_CC_ZERO,
                            gx::GX_CC_ONE,
                            gx::GX_CC_TEXC,
                            gx::GX_CC_CPREV,
                        ],
                        gx::GX_CA_APREV,
                        gxs::GX_TEV_KCSEL_K0,
                    );
                    tev(
                        gx::GX_TEVSTAGE3,
                        gx::GX_TEV_SWAP0,
                        [
                            gx::GX_CC_ZERO,
                            gx::GX_CC_CPREV,
                            gx::GX_CC_APREV,
                            gx::GX_CC_ZERO,
                        ],
                        gx::GX_CA_APREV,
                        gxs::GX_TEV_KCSEL_K0,
                    );
                }
            }

            gx::begin(gx::GX_QUADS, gx::GX_VTXFMT0, 4);
            for k in 0..4 {
                let c = match k {
                    0 => 0,
                    1 => 1,
                    2 => 3,
                    _ => 2,
                };
                let u = (if c & 1 != 0 { 1.0 } else { 0.0 }) + xo;
                let v = if c & 2 != 0 { 0.5 } else { -0.5 };
                let lx = u * q.w;
                let ly = v * q.h;
                let s = match q.origin {
                    PartOrigin::Left => 1.0 - u,
                    PartOrigin::Right => u + 1.0,
                    PartOrigin::Center => u + 0.5,
                };
                gx::position3f32(
                    (lx * ca - ly * sa) * TX + q.x,
                    (lx * sa + ly * ca) * TY + q.y,
                    0.0,
                );
                gx::tex_coord2f32(s, v + 0.5);
            }
            gx::end();
        }
        gx::set_tex_copy_src(0, 0, size as u16, size as u16);
        gx::set_tex_copy_dst(
            size as u16,
            size as u16,
            u32::from(gx::GX_TF_RGB5A3),
            gx::GX_FALSE,
        );
        gx::copy_tex(dst.as_mut_ptr().cast(), gx::GX_TRUE);
    }
}

/// Renders all enabled expression face masks for `model` on the GPU into `RGB5A3` textures.
pub fn mii_model_make_faces(
    model: &mut MiiModel,
    res: &MiiResource,
    clear: gx::GxColor,
) -> MiiResult<()> {
    let size = model.mask_size;
    let byte_size = mii_tex_rgb5a3_size(size, size) as usize;

    // SAFETY: Caller invokes this between frames on the GX drawing thread.
    unsafe {
        gx::set_pixel_fmt(gx::GX_PF_RGBA6_Z24, gx::GX_ZC_LINEAR);
        gx::pix_mode_sync();
        gx::set_copy_filter(
            gx::GX_FALSE,
            core::ptr::null(),
            gx::GX_FALSE,
            core::ptr::null(),
        );
        gx::set_color_update(gx::GX_TRUE);
        gx::set_alpha_update(gx::GX_TRUE);
        gx::set_z_mode(gx::GX_FALSE, gx::GX_ALWAYS, gx::GX_FALSE);
        gx::set_cull_mode(gx::GX_CULL_NONE);
        gx::set_alpha_compare(gx::GX_ALWAYS, 0, gxs::GX_AOP_AND, gx::GX_ALWAYS, 0);
        gx::set_blend_mode(
            gx::GX_BM_BLEND,
            gx::GX_BL_INVDSTALPHA,
            gx::GX_BL_ONE,
            gx::GX_LO_CLEAR,
        );
        gx::set_dst_alpha(gx::GX_FALSE, 0);
        gx::set_num_chans(1);
        gx::set_chan_ctrl(
            i32::from(gx::GX_COLOR0A0),
            gx::GX_DISABLE,
            gx::GX_SRC_REG,
            gx::GX_SRC_REG,
            gx::GX_LIGHTNULL as u8,
            gx::GX_DF_NONE,
            gx::GX_AF_NONE,
        );
        gx::set_num_tex_gens(1);
        gx::set_tex_coord_gen(
            gx::GX_TEXCOORD0,
            gx::GX_TG_MTX2X4,
            gx::GX_TG_TEX0,
            gx::GX_IDENTITY,
        );
        gx::set_tev_swap_mode_table(
            gx::GX_TEV_SWAP1,
            gx::GX_CH_RED,
            gx::GX_CH_RED,
            gx::GX_CH_RED,
            gx::GX_CH_ALPHA,
        );
        gx::set_tev_swap_mode_table(
            gx::GX_TEV_SWAP2,
            gx::GX_CH_GREEN,
            gx::GX_CH_GREEN,
            gx::GX_CH_GREEN,
            gx::GX_CH_ALPHA,
        );
        gx::set_tev_swap_mode_table(
            gx::GX_TEV_SWAP3,
            gx::GX_CH_BLUE,
            gx::GX_CH_BLUE,
            gx::GX_CH_BLUE,
            gx::GX_CH_ALPHA,
        );
        gx::clear_vtx_desc();
        gx::set_vtx_desc(gx::GX_VA_POS, gx::GX_DIRECT);
        gx::set_vtx_desc(gx::GX_VA_TEX0, gx::GX_DIRECT);
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT0,
            u32::from(gx::GX_VA_POS),
            gx::GX_POS_XYZ,
            gx::GX_F32,
            0,
        );
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT0,
            u32::from(gx::GX_VA_TEX0),
            gx::GX_TEX_ST,
            gx::GX_F32,
            0,
        );
        gx::set_copy_clear(
            gx::GxColor {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
            0x00FF_FFFF,
        );
    }

    let mut fresh: [Option<AlignedBuf>; MII_EXPR_COUNT] = Default::default();
    let mut made = 0usize;
    let res_build = (|| -> MiiResult<()> {
        for (e, slot) in fresh.iter_mut().enumerate() {
            if (model.expressions >> e) & 1 == 0 {
                continue;
            }
            let f = expression(&model.m, e);
            let mut dst = AlignedBuf::new_zeroed(byte_size)?;
            let mut tx: [GxPart; 5] = Default::default();
            tx[0] = gx_part_load(res, A_EYE, f.eye_type)?;
            tx[1] = gx_part_load(res, A_EYEBROW, usize::from(model.m.brow_type))?;
            tx[2] = gx_part_load(res, A_MOUTH, f.mouth_type)?;
            if model.m.mustache != 0 {
                tx[3] = gx_part_load(res, A_MUSTACHE, usize::from(model.m.mustache))?;
            }
            if model.m.mole != 0 {
                tx[4] = gx_part_load(res, A_MOLE, usize::from(model.m.mole))?;
            }
            // SAFETY: EFB copy and draw are serialized with `draw_done()` before `tx` drops.
            unsafe {
                if made == 0 {
                    gx::set_tex_copy_src(0, 0, size as u16, size as u16);
                    gx::set_tex_copy_dst(
                        size as u16,
                        size as u16,
                        u32::from(gx::GX_TF_RGB5A3),
                        gx::GX_FALSE,
                    );
                    gx::copy_tex(dst.as_mut_ptr().cast(), gx::GX_TRUE);
                }
                made += 1;
                dc_invalidate_range(dst.as_ptr().cast(), byte_size as u32);
            }
            gpu_face(&model.m, e, size, &mut tx, &mut dst);
            gx::draw_done();
            *slot = Some(dst);
        }
        Ok(())
    })();

    // SAFETY: Restore standard GX pixel format, swap tables, and Z writes, and clear corner.
    unsafe {
        for k in 0..4 {
            gx::set_tev_swap_mode(gx::GX_TEVSTAGE0 + k, gx::GX_TEV_SWAP0, gx::GX_TEV_SWAP0);
        }
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::set_pixel_fmt(gx::GX_PF_RGB8_Z24, gx::GX_ZC_LINEAR);
        gx::pix_mode_sync();
        if let Ok(mut scratch) = AlignedBuf::new_zeroed(byte_size) {
            gx::set_copy_clear(clear, 0x00FF_FFFF);
            gx::set_tex_copy_src(0, 0, size as u16, size as u16);
            gx::set_tex_copy_dst(
                size as u16,
                size as u16,
                u32::from(gx::GX_TF_RGB5A3),
                gx::GX_FALSE,
            );
            gx::copy_tex(scratch.as_mut_ptr().cast(), gx::GX_TRUE);
            gx::draw_done();
        }
        gx::invalidate_tex_all();
    }

    res_build?;

    for (e, buf_opt) in fresh.into_iter().enumerate() {
        let Some(buf) = buf_opt else {
            continue;
        };
        if model.mask[e].has_gx() {
            TEX_FREED.store(true, Ordering::Relaxed);
        }
        let mut t = MiiTex {
            w: size as u16,
            h: size as u16,
            wrap_s: 0,
            wrap_t: 0,
            rgba: Vec::new(),
            gx: Some(buf),
            obj: Default::default(),
            shared: None,
        };
        if let Some(cache) = &model.cache {
            cache.share_tex(&mut t);
        } else {
            t.init_gx_obj();
        }
        model.mask[e] = t;
    }
    model.faces_pending = false;
    Ok(())
}

/// Draws all live particles in `state` as camera-facing GX billboards.
pub fn mii_fx_draw(state: &MiiFxState, view: &Mtx) {
    let Some(fx) = state.fx_ref() else {
        return;
    };
    let (idx, n) = state.ordered_particles_raw();
    if n == 0 {
        return;
    }

    let id = mtx_identity();
    let mut obj = gx::GxTexObj::default();
    let mut last_e: Option<usize> = None;
    let mut last_t: Option<i16> = None;
    let mut u = 1.0f32;
    let mut v = 1.0f32;

    // SAFETY: Caller loaded projection and owns `view` and `fx` textures.
    unsafe {
        gx::clear_vtx_desc();
        gx::set_vtx_desc(gx::GX_VA_POS, gx::GX_DIRECT);
        gx::set_vtx_desc(gx::GX_VA_TEX0, gx::GX_DIRECT);
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT2,
            u32::from(gx::GX_VA_POS),
            gx::GX_POS_XYZ,
            gx::GX_F32,
            0,
        );
        gx::set_vtx_attr_fmt(
            gx::GX_VTXFMT2,
            u32::from(gx::GX_VA_TEX0),
            gx::GX_TEX_ST,
            gx::GX_F32,
            0,
        );
        gx::load_pos_mtx_imm(&id, gx::GX_PNMTX0);
        gx::set_current_mtx(gx::GX_PNMTX0);
        gx::set_num_chans(0);
        gx::set_num_tex_gens(1);
        gx::set_tex_coord_gen(
            gx::GX_TEXCOORD0,
            gx::GX_TG_MTX2X4,
            gx::GX_TG_TEX0,
            gx::GX_IDENTITY,
        );
        gx::set_num_tev_stages(1);
        gx::set_tev_order(
            gx::GX_TEVSTAGE0,
            gx::GX_TEXCOORD0 as u8,
            gx::GX_TEXMAP0,
            gx::GX_COLORNULL,
        );
        gx::set_tev_color_in(
            gx::GX_TEVSTAGE0,
            gx::GX_CC_KONST,
            gx::GX_CC_C0,
            gx::GX_CC_TEXC,
            gx::GX_CC_ZERO,
        );
        gx::set_tev_color_op(
            gx::GX_TEVSTAGE0,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
        gx::set_tev_alpha_in(
            gx::GX_TEVSTAGE0,
            gx::GX_CA_ZERO,
            gx::GX_CA_A0,
            gx::GX_CA_TEXA,
            gx::GX_CA_ZERO,
        );
        gx::set_tev_alpha_op(
            gx::GX_TEVSTAGE0,
            gx::GX_TEV_ADD,
            gx::GX_TB_ZERO,
            gx::GX_CS_SCALE_1,
            gx::GX_TRUE,
            gx::GX_TEVPREV,
        );
        gx::set_tev_k_color_sel(gx::GX_TEVSTAGE0, gxs::GX_TEV_KCSEL_K1);
        gx::set_cull_mode(gx::GX_CULL_NONE);

        for &pi in &idx[..n] {
            let ParticleDrawInfo {
                emitter: em_idx,
                texture: tex_idx,
                pos,
                vel,
                size,
                scale,
                rot_z,
                color,
            } = state.particle_draw_info(pi);
            let e = &fx.emitter[em_idx];
            if (e.draw & 0x400) != 0
                || (e.common & 2) != 0
                || tex_idx < 0
                || (tex_idx as usize) >= fx.ntex
            {
                continue;
            }
            let t = &fx.tex[tex_idx as usize];
            let Some(t_bytes) = t.gx_bytes() else {
                continue;
            };
            if last_e != Some(em_idx) {
                gx::set_blend_mode(e.blend[0], e.blend[1], e.blend[2], e.blend[3]);
                gx::set_alpha_compare(e.cmp[0], e.ref_val[0], e.cmp[2], e.cmp[1], e.ref_val[1]);
                gx::set_z_mode(
                    if (e.draw & 1) != 0 {
                        gx::GX_TRUE
                    } else {
                        gx::GX_FALSE
                    },
                    e.zfunc,
                    if (e.draw & 2) != 0 {
                        gx::GX_TRUE
                    } else {
                        gx::GX_FALSE
                    },
                );
                gx::set_z_comp_loc(if (e.draw & 4) != 0 {
                    gx::GX_TRUE
                } else {
                    gx::GX_FALSE
                });
                last_t = None;
            }
            if last_e != Some(em_idx) || last_t != Some(tex_idx) {
                let ws = (e.wrap & 3) as u8;
                let wt = ((e.wrap >> 2) & 3) as u8;
                gx::init_tex_obj(
                    &mut obj,
                    t_bytes.as_ptr() as *mut c_void,
                    gx::GxTexObjInit {
                        wd: t.w,
                        ht: t.h,
                        fmt: t.fmt,
                        wrap_s: if ws > 2 { 0 } else { ws },
                        wrap_t: if wt > 2 { 0 } else { wt },
                        mipmap: gx::GX_FALSE,
                    },
                );
                gx::init_tex_obj_lod(
                    &mut obj,
                    gx::GxTexObjLod {
                        minfilt: gx::GX_LINEAR,
                        magfilt: gx::GX_LINEAR,
                        minlod: 0.0,
                        maxlod: 0.0,
                        lodbias: 0.0,
                        biasclamp: gx::GX_FALSE,
                        edgelod: gx::GX_FALSE,
                        maxaniso: gx::GX_ANISO_1,
                    },
                );
                let _ = gx::load_tex_obj(&mut obj, gx::GX_TEXMAP0 as u8);
                u = if ws == 2 { 2.0 } else { 1.0 };
                v = if wt == 2 { 2.0 } else { 1.0 };
            }
            last_e = Some(em_idx);
            last_t = Some(tex_idx);

            gx::set_tev_color(
                gx::GX_TEVREG0,
                gx::GxColor {
                    r: color[0][0] as u8,
                    g: color[0][1] as u8,
                    b: color[0][2] as u8,
                    a: color[0][3] as u8,
                },
            );
            gx::set_tev_k_color(
                gxs::GX_KCOLOR1,
                gx::GxColor {
                    r: color[1][0] as u8,
                    g: color[1][1] as u8,
                    b: color[1][2] as u8,
                    a: 255,
                },
            );

            let mut c = [0.0f32; 3];
            for j in 0..3 {
                c[j] = view[j][0] * pos[0] + view[j][1] * pos[1] + view[j][2] * pos[2] + view[j][3];
            }
            let w = size[0] * scale[0] * 0.5;
            let h = size[1] * scale[1] * 0.5;
            let mut a = rot_z;
            if e.bb == 2 {
                let mx = view[0][0] * vel[0] + view[0][1] * vel[1] + view[0][2] * vel[2];
                let my = view[1][0] * vel[0] + view[1][1] * vel[1] + view[1][2] * vel[2];
                if mx * mx + my * my > 1e-12 {
                    a += libm::atan2f(my, mx) - PI * 0.5;
                }
            }
            let ca = libm::cosf(a);
            let sa = libm::sinf(a);
            let x = [-w, w, w, -w];
            let y = [h, h, -h, -h];
            gx::begin(gx::GX_QUADS, gx::GX_VTXFMT2, 4);
            for j in 0..4 {
                gx::position3f32(
                    c[0] + x[j] * ca - y[j] * sa,
                    c[1] + x[j] * sa + y[j] * ca,
                    c[2],
                );
                gx::tex_coord2f32(
                    if j == 1 || j == 2 { u } else { 0.0 },
                    if j >= 2 { v } else { 0.0 },
                );
            }
            gx::end();
        }

        // Restore Z writes so frame copies clear Z properly.
        gx::set_z_mode(gx::GX_TRUE, gx::GX_LEQUAL, gx::GX_TRUE);
        gx::set_z_comp_loc(gx::GX_TRUE);
    }
}
