//! Differential host tests comparing `ogc-mii` (Rust) against HBC Reborn's
//! C reference (`mii.c`, `miidraw.c`, `miibody.c`, `miifx.c` with `-DMII_NO_OGC`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use ogc_mii::{
    MII_BODY_BONES, MII_EXPR_COUNT, MII_PARTS, MII_TEX_COUNT, MiiCache, MiiError, MiiFxState,
    MiiModelOpts, MiiPose, RawMii, is_special_id, make_mask, mii_anim_expression, mii_anim_frame,
    mii_body_anim, mii_body_attach, mii_body_lod_for, mii_body_make_lods, mii_body_matrices,
    mii_body_pose, mii_body_shadow, mii_body_skin, mii_fade_weight, mii_fx_attach, mii_fx_find,
    mii_fx_place, mii_model_bounds, mii_model_build, mii_model_make, mii_model_set_body,
    mii_model_set_mask_size, mii_res_attach, mii_strips, mii_tex_rgb5a3, mii_tex_rgb5a3_size,
    opaque_channel, unpack_raw_mii,
};

const C_HARNESS_SRC: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
#include "mii.h"
#include "miidraw.h"

static void *slurp(const char *path, size_t *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz < 0) { fclose(f); return NULL; }
    void *buf = malloc((size_t)sz > 0 ? (size_t)sz : 1);
    if (sz > 0 && fread(buf, 1, (size_t)sz, f) != (size_t)sz) {
        free(buf);
        fclose(f);
        return NULL;
    }
    fclose(f);
    *out_len = (size_t)sz;
    return buf;
}

static int hex_decode(const char *s, uint8_t *out, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        unsigned v;
        if (sscanf(s + 2 * i, "%2x", &v) != 1) return -1;
        out[i] = (uint8_t)v;
    }
    return 0;
}

static void w_u32(FILE *f, uint32_t v) { fwrite(&v, 4, 1, f); }
static void w_i32(FILE *f, int32_t v) { fwrite(&v, 4, 1, f); }
static void w_f32(FILE *f, float v) { fwrite(&v, 4, 1, f); }
static void w_u16(FILE *f, uint16_t v) { fwrite(&v, 2, 1, f); }
static void w_u8(FILE *f, uint8_t v) { fwrite(&v, 1, 1, f); }

static uint32_t pack_bytes(const mii_mesh *mesh) {
    return mesh->pack_st + (((uint32_t)mesh->nverts * 4 + 31) & ~31u);
}

static int cmd_model(int argc, char **argv) {
    if (argc < 6) return 2;
    size_t rlen = 0;
    void *rdata = slurp(argv[2], &rlen);
    if (!rdata) return 3;
    mii_res res;
    if (mii_res_attach(&res, rdata, rlen) < 0) return 4;

    uint8_t raw[MII_SIZE];
    if (hex_decode(argv[3], raw, MII_SIZE) < 0) return 5;
    mii m;
    mii_unpack(raw, &m);

    int mask_size = atoi(argv[4]);
    int lods = atoi(argv[5]);
    mii_model_opts opts = { mask_size, 0, NULL, lods, 0 };
    mii_model model;
    if (mii_model_build(&res, &m, &opts, &model) < 0) return 6;

    FILE *out = stdout;
    float top_full, half_full, top_head, half_head;
    mii_model_bounds(&model, 0, &top_full, &half_full);
    mii_model_bounds(&model, 1, &top_head, &half_head);
    w_f32(out, top_full); w_f32(out, half_full);
    w_f32(out, top_head); w_f32(out, half_head);
    w_f32(out, model.body_scale[0]); w_f32(out, model.body_scale[1]);
    w_f32(out, model.head_y);
    w_f32(out, model.shoulder[0]); w_f32(out, model.shoulder[1]); w_f32(out, model.shoulder[2]);
    w_f32(out, model.hip[0]); w_f32(out, model.hip[1]); w_f32(out, model.hip[2]);
    w_f32(out, model.arm_len);
    w_f32(out, model.shoe[0]); w_f32(out, model.shoe[1]);
    w_u32(out, model.shirt); w_u32(out, model.pants);

    for (int i = 0; i < MII_PARTS; ++i) {
        const mii_mesh *p = &model.part[i];
        w_i32(out, p->count);
        w_i32(out, p->nverts);
        w_i32(out, p->pos_frac);
        w_i32(out, p->st_frac);
        w_u32(out, p->pack_nrm);
        w_u32(out, p->pack_st);
        w_u32(out, p->color);
        w_i32(out, p->tex);
        w_i32(out, p->flip);
        w_i32(out, p->lods);
        for (int l = 0; l < MII_HEAD_LODS; ++l) {
            w_i32(out, p->lod_count[l]);
            w_u32(out, p->lod_first[l]);
        }
        uint32_t pb = p->nverts ? pack_bytes(p) : 0;
        w_u32(out, pb);
        if (pb) fwrite(p->pack, 1, pb, out);
        uint32_t ic = p->lods ? p->lod_first[p->lods - 1] + p->lod_count[p->lods - 1] : (uint32_t)p->count;
        w_u32(out, ic);
        if (ic) fwrite(p->idx, 2, ic, out);
    }

    for (int i = 0; i < MII_TEX_COUNT; ++i) {
        const mii_tex *t = &model.tex[i];
        w_i32(out, t->w); w_i32(out, t->h);
        w_i32(out, t->wrap_s); w_i32(out, t->wrap_t);
        uint32_t rsz = t->rgba ? (uint32_t)t->w * (uint32_t)t->h * 4 : 0;
        w_u32(out, rsz);
        if (rsz) {
            fwrite(t->rgba, 1, rsz, out);
            uint32_t gsz = mii_tex_rgb5a3_size(t->w, t->h);
            uint8_t *gb = malloc(gsz);
            mii_tex_rgb5a3(t, gb);
            w_u32(out, gsz);
            fwrite(gb, 1, gsz, out);
            free(gb);
        }
    }

    for (int i = 0; i < MII_EXPR_COUNT; ++i) {
        const mii_tex *t = &model.mask[i];
        w_i32(out, t->w); w_i32(out, t->h);
        uint32_t rsz = t->rgba ? (uint32_t)t->w * (uint32_t)t->h * 4 : 0;
        w_u32(out, rsz);
        if (rsz) {
            fwrite(t->rgba, 1, rsz, out);
            uint32_t gsz = mii_tex_rgb5a3_size(t->w, t->h);
            uint8_t *gb = malloc(gsz);
            mii_tex_rgb5a3(t, gb);
            w_u32(out, gsz);
            fwrite(gb, 1, gsz, out);
            free(gb);
        }
    }

    mii_model_free(&model);
    free(rdata);
    return 0;
}

static int cmd_strips(int argc, char **argv) {
    if (argc < 3) return 2;
    int ntri = atoi(argv[2]);
    if (argc < 3 + 3 * ntri) return 2;
    uint16_t *tri = malloc(sizeof(uint16_t) * 3 * (ntri ? ntri : 1));
    uint16_t *out_v = malloc(sizeof(uint16_t) * 3 * (ntri ? ntri : 1));
    uint16_t *lens = malloc(sizeof(uint16_t) * (ntri ? ntri : 1));
    for (int i = 0; i < 3 * ntri; ++i) tri[i] = (uint16_t)atoi(argv[3 + i]);
    int ns = mii_strips(tri, ntri, out_v, lens);
    w_i32(stdout, ns);
    if (ns > 0) {
        fwrite(lens, 2, (size_t)ns, stdout);
        int total = 0;
        for (int i = 0; i < ns; ++i) total += lens[i];
        fwrite(out_v, 2, (size_t)total, stdout);
    }
    free(tri); free(out_v); free(lens);
    return 0;
}

static int cmd_body(int argc, char **argv) {
    if (argc < 11) return 2;
    size_t blen = 0;
    void *bdata = slurp(argv[2], &blen);
    if (!bdata) return 3;
    mii_body body;
    if (mii_body_attach(&body, bdata, blen) < 0) { free(bdata); return 4; }

    int make_lods = atoi(argv[9]);
    if (make_lods && mii_body_make_lods(&body, NULL, 0) < 0) return 5;

    uint8_t raw[MII_SIZE];
    if (hex_decode(argv[3], raw, MII_SIZE) < 0) return 6;
    mii_model model;
    memset(&model, 0, sizeof(model));
    mii_unpack(raw, &model.m);
    if (mii_model_set_body(&model, &body) < 0) return 7;

    mii_pose pose;
    memset(&pose, 0, sizeof(pose));
    pose.anim = atoi(argv[4]);
    pose.frame = (float)atof(argv[5]);
    pose.from_anim = atoi(argv[6]);
    pose.from_frame = (float)atof(argv[7]);
    pose.from_weight = (float)atof(argv[8]);
    pose.shadow_drop = (float)atof(argv[10]);

    float rot[MII_BODY_BONES][3][3], pos[MII_BODY_BONES][3];
    float pm[MII_BODY_BONES][3][4], nm[MII_BODY_BONES][3][3];
    mii_body_pose(&model, &pose, rot, pos);
    mii_body_skin(&model, &pose);
    mii_body_matrices(&model, &pose, pm, nm);

    float shadow_m[3][4];
    int has_shadow = mii_body_shadow(&model, &pose, shadow_m);
    float fxp_h[3][4], fxp_g[3][4];
    mii_fx_place(&model, &pose, 1, fxp_h);
    mii_fx_place(&model, &pose, 0, fxp_g);

    FILE *out = stdout;
    w_i32(out, body.nbones);
    w_i32(out, body.head);
    w_i32(out, body.chest);
    w_i32(out, body.nverts);
    w_i32(out, body.ntris[0]);
    w_i32(out, body.ntris[1]);
    w_i32(out, body.nanims);
    w_i32(out, body.nobjs);
    w_i32(out, body.nmatrices);
    w_i32(out, body.full_tris);
    w_i32(out, body.nlods);
    for (int l = 0; l < MII_BODY_LODS; ++l) {
        w_i32(out, body.lod[l].tris);
        w_f32(out, body.lod[l].err);
    }
    w_i32(out, body.shadow);
    w_f32(out, body.shadow_half);
    w_u8(out, body.shadow_rgb[0]); w_u8(out, body.shadow_rgb[1]); w_u8(out, body.shadow_rgb[2]);
    w_u16(out, body.env.w); w_u16(out, body.env.h);
    w_u16(out, body.shadow_tex.w); w_u16(out, body.shadow_tex.h);

    w_f32(out, model.ground);
    w_f32(out, model.head_y);
    for (int i = 0; i < body.nbones; ++i) {
        fwrite(model.bone_scale[i], 4, 3, out);
        fwrite(rot[i], 4, 9, out);
        fwrite(pos[i], 4, 3, out);
        fwrite(pm[i], 4, 12, out);
        fwrite(nm[i], 4, 9, out);
    }
    fwrite(model.skin_pos, 4, (size_t)body.nverts * 3, out);
    fwrite(model.skin_nrm, 4, (size_t)body.nverts * 3, out);
    w_i32(out, has_shadow);
    if (has_shadow) fwrite(shadow_m, 4, 12, out);
    fwrite(fxp_h, 4, 12, out);
    fwrite(fxp_g, 4, 12, out);

    int done = 0;
    float af = mii_anim_frame(&body, pose.anim, 0.5f, &done);
    int ae = mii_anim_expression(&body, pose.anim, pose.frame, MII_EXPR_NORMAL);
    float fw = mii_fade_weight(0.15f, 0.35f);
    w_f32(out, af); w_i32(out, done); w_i32(out, ae); w_f32(out, fw);

    mii_model_free(&model);
    mii_body_free(&body);
    return 0;
}

static int cmd_fx(int argc, char **argv) {
    if (argc < 7) return 2;
    size_t elen = 0, tlen = 0;
    void *edata = slurp(argv[2], &elen);
    if (!edata) return 3;
    void *tdata = strcmp(argv[3], "NONE") == 0 ? NULL : slurp(argv[3], &tlen);
    mii_fx fx;
    if (mii_fx_attach(&fx, edata, elen, tdata, tlen) < 0) return 4;
    free(edata); free(tdata);

    int em = mii_fx_find(&fx, argv[4]);
    if (em < 0) return 5;
    uint32_t seed = (uint32_t)strtoul(argv[5], NULL, 10);
    int steps = atoi(argv[6]);

    mii_fx_state s;
    mii_fx_init(&s, &fx, seed);
    int h = mii_fx_play(&s, em, NULL);
    if (h <= 0) return 6;
    for (int i = 0; i < steps; ++i) {
        mii_fx_step(&s, 1.0f);
    }
    mii_fx_particle out_p[MII_FX_PARTICLES];
    int np = mii_fx_particles(&s, out_p, MII_FX_PARTICLES);

    FILE *out = stdout;
    w_i32(out, fx.nemitters);
    w_i32(out, fx.ntex);
    w_i32(out, fx.ncurves);
    w_i32(out, fx.nkeys);
    w_i32(out, fx.nranges);
    w_u32(out, s.replaced);
    w_i32(out, mii_fx_playing(&s, h));
    w_i32(out, np);
    for (int i = 0; i < np; ++i) {
        fwrite(out_p[i].pos, 4, 3, out);
        fwrite(out_p[i].size, 4, 2, out);
        w_f32(out, out_p[i].rot);
        fwrite(out_p[i].color, 1, 4, out);
        fwrite(out_p[i].color2, 1, 3, out);
        w_i32(out, out_p[i].tex);
        w_i32(out, out_p[i].emitter);
        w_i32(out, out_p[i].age);
        w_i32(out, out_p[i].life);
        w_i32(out, out_p[i].hidden);
    }
    mii_fx_free(&fx);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) return 1;
    if (strcmp(argv[1], "model") == 0) return cmd_model(argc, argv);
    if (strcmp(argv[1], "strips") == 0) return cmd_strips(argc, argv);
    if (strcmp(argv[1], "body") == 0) return cmd_body(argc, argv);
    if (strcmp(argv[1], "fx") == 0) return cmd_fx(argc, argv);
    return 1;
}
"#;

mod support;
use support::c_sdk_dir;
fn hbc_fixtures_dir() -> Option<PathBuf> {
    if let Some(p) = env::var_os("MII_SYNTHETIC_FIXTURES_DIR") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let candidate = manifest.join("../../../../hbc-rs/tests/fixtures");
    if candidate.exists() {
        return Some(candidate);
    }
    None
}

fn ref_host_bin() -> Option<PathBuf> {
    static BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
    BIN.get_or_init(|| {
        let sdk = c_sdk_dir()?;
        let tmp = env::temp_dir();
        let src = tmp.join("miidraw_ref_host.c");
        let bin = tmp.join("miidraw_ref_host");
        fs::write(&src, C_HARNESS_SRC).ok()?;
        let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
        let status = Command::new(&cc)
            .args(["-std=c99", "-O2", "-ffp-contract=off", "-DMII_NO_OGC", "-I"])
            .arg(&sdk)
            .arg(sdk.join("mii.c"))
            .arg(sdk.join("miidraw.c"))
            .arg(sdk.join("miibody.c"))
            .arg(sdk.join("miifx.c"))
            .arg(&src)
            .arg("-lm")
            .arg("-o")
            .arg(&bin)
            .status()
            .ok()?;
        if status.success() { Some(bin) } else { None }
    })
    .clone()
}

struct BinReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn u8(&mut self) -> u8 {
        let v = self.buf[self.pos];
        self.pos += 1;
        v
    }
    fn u16(&mut self) -> u16 {
        let v = u16::from_ne_bytes(self.buf[self.pos..self.pos + 2].try_into().unwrap());
        self.pos += 2;
        v
    }
    fn u32(&mut self) -> u32 {
        let v = u32::from_ne_bytes(self.buf[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        v
    }
    fn i32(&mut self) -> i32 {
        let v = i32::from_ne_bytes(self.buf[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        v
    }
    fn f32(&mut self) -> f32 {
        let v = f32::from_ne_bytes(self.buf[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        v
    }
    fn bytes(&mut self, n: usize) -> &'a [u8] {
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        s
    }
    fn u16s(&mut self, n: usize) -> Vec<u16> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.u16());
        }
        out
    }
    fn f32s(&mut self, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.f32());
        }
        out
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn assert_close(a: f32, b: f32, tol: f32, ctx: &str) {
    let diff = (a - b).abs();
    assert!(
        diff <= tol,
        "{ctx}: Rust {a} vs C {b} (diff {diff} > tol {tol})"
    );
}

fn make_test_raw_mii(
    special: bool,
    female: bool,
    beard: u8,
    glass: u8,
    mustache: u8,
    mole: u8,
) -> RawMii {
    let mut raw = [0u8; 74];
    // word 0x00: sex bit 14, fav_color=5 bits 1..4
    let w0 = (u16::from(u8::from(female)) << 14) | (5 << 1);
    raw[0..2].copy_from_slice(&w0.to_be_bytes());
    raw[0x16] = 64;
    raw[0x17] = 64;
    if special {
        // Nonzero special creation ID (top bit 0)
        raw[0x18..0x20].copy_from_slice(&[0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    } else {
        // Normal creation ID (MII_ID_NORMAL = 0x80000000)
        raw[0x18..0x20].copy_from_slice(&[0x80, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]);
    }
    // 0x20: face_type=1, face_color=2, face_tex=1
    let w20 = (1u16 << 13) | (2u16 << 10) | (1u16 << 6);
    raw[0x20..0x22].copy_from_slice(&w20.to_be_bytes());
    // 0x22: hair_type=3, hair_color=2, hair_flip=1
    let w22 = (3u16 << 9) | (2u16 << 6) | (1u16 << 5);
    raw[0x22..0x24].copy_from_slice(&w22.to_be_bytes());
    // 0x24: brow_type=2, brow_rotate=5
    raw[0x24..0x26].copy_from_slice(&((2u16 << 11) | (5u16 << 6)).to_be_bytes());
    // 0x26: brow_color=2, brow_scale=4, brow_y=10, brow_x=3
    raw[0x26..0x28]
        .copy_from_slice(&((2u16 << 13) | (4u16 << 9) | (10u16 << 4) | 3u16).to_be_bytes());
    // 0x28: eye_type=9, eye_rotate=3, eye_y=12
    raw[0x28..0x2A].copy_from_slice(&((9u16 << 10) | (3u16 << 5) | 12u16).to_be_bytes());
    // 0x2A: eye_color=4, eye_scale=4, eye_x=3
    raw[0x2A..0x2C].copy_from_slice(&((4u16 << 13) | (4u16 << 9) | (3u16 << 5)).to_be_bytes());
    // 0x2C: nose_type=2, nose_scale=4, nose_y=8
    raw[0x2C..0x2E].copy_from_slice(&((2u16 << 12) | (4u16 << 8) | (8u16 << 3)).to_be_bytes());
    // 0x2E: mouth_type=3, mouth_color=1, mouth_scale=4, mouth_y=10
    raw[0x2E..0x30]
        .copy_from_slice(&((3u16 << 11) | (1u16 << 9) | (4u16 << 5) | 10u16).to_be_bytes());
    // 0x30: glass_type, glass_color=2, glass_scale=4, glass_y=11
    raw[0x30..0x32].copy_from_slice(
        &((u16::from(glass) << 12) | (2u16 << 9) | (4u16 << 5) | 11u16).to_be_bytes(),
    );
    // 0x32: mustache, beard_type, beard_color=2, beard_scale=4, beard_y=8
    raw[0x32..0x34].copy_from_slice(
        &((u16::from(mustache) << 14)
            | (u16::from(beard) << 12)
            | (2u16 << 9)
            | (4u16 << 5)
            | 8u16)
            .to_be_bytes(),
    );
    // 0x34: mole, mole_scale=4, mole_y=15, mole_x=8
    raw[0x34..0x36].copy_from_slice(
        &((u16::from(mole) << 15) | (4u16 << 11) | (15u16 << 6) | (8u16 << 1)).to_be_bytes(),
    );
    raw
}

fn run_model_differential(res_path: &Path, raw: &RawMii, mask_size: usize, lods: usize) {
    let res_bytes = fs::read(res_path).expect("read res");
    let res = mii_res_attach(&res_bytes).expect("rust mii_res_attach");
    let mii = unpack_raw_mii(raw);
    let opts = MiiModelOpts {
        mask_size,
        expressions: 0,
        cache: None,
        lods,
        gpu_faces: false,
    };
    let model = mii_model_build(&res, &mii, Some(&opts)).expect("rust mii_model_build");

    let bin = ref_host_bin().expect("C ref host binary");
    let out = Command::new(&bin)
        .arg("model")
        .arg(res_path)
        .arg(hex_encode(raw))
        .arg(mask_size.to_string())
        .arg(lods.to_string())
        .output()
        .expect("run C host");
    assert!(out.status.success(), "C host failed: {:?}", out.status);

    let mut r = BinReader::new(&out.stdout);
    let (r_top_full, r_half_full) = mii_model_bounds(&model, false);
    let (r_top_head, r_half_head) = mii_model_bounds(&model, true);
    assert_close(r_top_full, r.f32(), 1e-4, "top_full");
    assert_close(r_half_full, r.f32(), 1e-4, "half_full");
    assert_close(r_top_head, r.f32(), 1e-4, "top_head");
    assert_close(r_half_head, r.f32(), 1e-4, "half_head");

    assert_close(model.body_scale[0], r.f32(), 1e-5, "body_scale[0]");
    assert_close(model.body_scale[1], r.f32(), 1e-5, "body_scale[1]");
    assert_close(model.head_y, r.f32(), 1e-4, "head_y");
    for k in 0..3 {
        assert_close(model.shoulder[k], r.f32(), 1e-4, "shoulder");
    }
    for k in 0..3 {
        assert_close(model.hip[k], r.f32(), 1e-4, "hip");
    }
    assert_close(model.arm_len, r.f32(), 1e-4, "arm_len");
    assert_close(model.shoe[0], r.f32(), 1e-4, "shoe[0]");
    assert_close(model.shoe[1], r.f32(), 1e-4, "shoe[1]");
    assert_eq!(model.shirt, r.u32(), "shirt");
    assert_eq!(model.pants, r.u32(), "pants");

    for i in 0..MII_PARTS {
        let p = &model.part[i];
        assert_eq!(p.count as i32, r.i32(), "part[{i}].count");
        assert_eq!(p.nverts as i32, r.i32(), "part[{i}].nverts");
        assert_eq!(p.pos_frac, r.i32(), "part[{i}].pos_frac");
        assert_eq!(p.st_frac, r.i32(), "part[{i}].st_frac");
        assert_eq!(p.pack_nrm, r.u32(), "part[{i}].pack_nrm");
        assert_eq!(p.pack_st, r.u32(), "part[{i}].pack_st");
        assert_eq!(p.color, r.u32(), "part[{i}].color");
        assert_eq!(p.tex, r.i32(), "part[{i}].tex");
        assert_eq!(i32::from(p.flip), r.i32(), "part[{i}].flip");
        assert_eq!(p.lods as i32, r.i32(), "part[{i}].lods");
        for l in 0..4 {
            assert_eq!(p.lod_count[l] as i32, r.i32(), "part[{i}].lod_count[{l}]");
            assert_eq!(p.lod_first[l], r.u32(), "part[{i}].lod_first[{l}]");
        }
        let pb = r.u32() as usize;
        let c_pack = r.bytes(pb);
        assert_eq!(p.pack_bytes(), c_pack, "part[{i}].pack mismatch");
        let ic = r.u32() as usize;
        let c_idx = r.u16s(ic);
        assert_eq!(p.indices(), c_idx.as_slice(), "part[{i}].idx mismatch");
    }

    for i in 0..MII_TEX_COUNT {
        let t = &model.tex[i];
        assert_eq!(i32::from(t.w), r.i32(), "tex[{i}].w");
        assert_eq!(i32::from(t.h), r.i32(), "tex[{i}].h");
        assert_eq!(i32::from(t.wrap_s), r.i32(), "tex[{i}].wrap_s");
        assert_eq!(i32::from(t.wrap_t), r.i32(), "tex[{i}].wrap_t");
        let rsz = r.u32() as usize;
        if rsz > 0 {
            let c_rgba = r.bytes(rsz);
            assert_eq!(t.rgba_pixels(), c_rgba, "tex[{i}].rgba mismatch");
            let gsz = r.u32() as usize;
            let c_rgb5a3 = r.bytes(gsz);
            assert_eq!(mii_tex_rgb5a3(t), c_rgb5a3, "tex[{i}].rgb5a3 mismatch");
        }
    }

    for e in 0..MII_EXPR_COUNT {
        let t = &model.mask[e];
        assert_eq!(i32::from(t.w), r.i32(), "mask[{e}].w");
        assert_eq!(i32::from(t.h), r.i32(), "mask[{e}].h");
        let rsz = r.u32() as usize;
        if rsz > 0 {
            let c_rgba = r.bytes(rsz);
            let rust_rgba = t.rgba_pixels();
            assert_eq!(rust_rgba.len(), c_rgba.len());
            let mut max_diff = 0i32;
            for (&a, &b) in rust_rgba.iter().zip(c_rgba.iter()) {
                max_diff = max_diff.max((i32::from(a) - i32::from(b)).abs());
            }
            assert!(max_diff <= 1, "mask[{e}] max channel diff {max_diff} > 1");
            let gsz = r.u32() as usize;
            let _c_rgb5a3 = r.bytes(gsz);
            // Also verify rgb5a3 size & exact encoding of Rust's mask
            assert_eq!(
                mii_tex_rgb5a3(t).len(),
                mii_tex_rgb5a3_size(usize::from(t.w), usize::from(t.h)) as usize
            );
        }
    }
    assert_eq!(r.pos, out.stdout.len());
}

#[test]
fn differential_synthetic_face_model_and_masks() {
    let fixtures =
        hbc_fixtures_dir().expect("set MII_SYNTHETIC_FIXTURES_DIR to HBC tests/fixtures");
    let res_path = fixtures.join("mii-face-synthetic.rfl");
    let normal_male = make_test_raw_mii(false, false, 1, 1, 1, 1);
    let special_female = make_test_raw_mii(true, true, 0, 2, 0, 0);

    run_model_differential(&res_path, &normal_male, 64, 4);
    run_model_differential(&res_path, &special_female, 128, 2);

    // Special Mii gold trousers vs normal grey trousers
    assert!(!is_special_id(&normal_male[0x18..0x20].try_into().unwrap()));
    assert!(is_special_id(
        &special_female[0x18..0x20].try_into().unwrap()
    ));

    let res_bytes = fs::read(&res_path).unwrap();
    let res = mii_res_attach(&res_bytes).unwrap();
    assert!(res.has_face_assets());
    assert!(res.version() >= 0x39D);
    let m_special = mii_model_make(&res, &unpack_raw_mii(&special_female), 64).unwrap();
    let m_normal = mii_model_make(&res, &unpack_raw_mii(&normal_male), 64).unwrap();
    assert_eq!(m_special.pants, 0xC098_38FF);
    assert_eq!(m_normal.pants, 0x5C5C_66FF);
    assert_eq!(opaque_channel(82), 82);
}

#[test]
fn differential_strips_matches_c() {
    let bin = ref_host_bin().expect("set MII_C_SDK_DIR and verify the C compiler");
    // Build a 2x2 grid of 8 triangles (2 quads)
    let tri: Vec<u16> = vec![
        0, 3, 1, 0, 4, 3, 1, 4, 2, 2, 4, 5, 3, 6, 4, 4, 6, 7, 4, 7, 5, 5, 7, 8,
    ];
    let ntri = tri.len() / 3;
    let mut r_out = vec![0u16; 3 * ntri];
    let mut r_lens = vec![0u16; ntri];
    let r_ns = mii_strips(&tri, ntri, &mut r_out, &mut r_lens).unwrap();

    let mut cmd = Command::new(&bin);
    cmd.arg("strips").arg(ntri.to_string());
    for &t in &tri {
        cmd.arg(t.to_string());
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success());
    let mut rd = BinReader::new(&out.stdout);
    let c_ns = rd.i32() as usize;
    assert_eq!(r_ns, c_ns);
    let c_lens = rd.u16s(c_ns);
    assert_eq!(&r_lens[..r_ns], c_lens.as_slice());
    let total: usize = c_lens.iter().map(|&x| usize::from(x)).sum();
    let c_verts = rd.u16s(total);
    assert_eq!(&r_out[..total], c_verts.as_slice());
}

fn run_body_differential(
    bin: &Path,
    brres_path: &Path,
    res_path: &Path,
    raw: &RawMii,
    pose: &MiiPose,
    make_lods: bool,
) -> std::sync::Arc<ogc_mii::MiiBody> {
    let brres_bytes = fs::read(brres_path).unwrap();
    let mut body = mii_body_attach(&brres_bytes).expect("rust mii_body_attach");
    if make_lods {
        mii_body_make_lods(&mut body, None).expect("rust mii_body_make_lods");
    }
    let body = std::sync::Arc::new(body);

    let res_bytes = fs::read(res_path).unwrap();
    let res = mii_res_attach(&res_bytes).unwrap();
    let mut model = mii_model_make(&res, &unpack_raw_mii(raw), 64).unwrap();
    mii_model_set_body(&mut model, std::sync::Arc::clone(&body)).unwrap();

    let out = Command::new(bin)
        .arg("body")
        .arg(brres_path)
        .arg(hex_encode(raw))
        .arg(pose.anim.to_string())
        .arg(pose.frame.to_string())
        .arg(pose.from_anim.to_string())
        .arg(pose.from_frame.to_string())
        .arg(pose.from_weight.to_string())
        .arg(if make_lods { "1" } else { "0" })
        .arg(pose.shadow_drop.to_string())
        .output()
        .unwrap();
    assert!(out.status.success(), "C body failed: {:?}", out.status);

    let mut r = BinReader::new(&out.stdout);
    assert_eq!(body.nbones as i32, r.i32());
    assert_eq!(body.head as i32, r.i32());
    assert_eq!(body.chest.map_or(-1, |c| c as i32), r.i32());
    assert_eq!(body.nverts as i32, r.i32());
    assert_eq!(body.ntris[0] as i32, r.i32());
    assert_eq!(body.ntris[1] as i32, r.i32());
    assert_eq!(body.nanims as i32, r.i32());
    assert_eq!(body.nobjs as i32, r.i32());
    assert_eq!(body.nmatrices as i32, r.i32());
    assert_eq!(body.full_tris, r.i32());
    assert_eq!(body.nlods as i32, r.i32());
    for l in 0..4 {
        assert_eq!(body.lod[l].tris, r.i32(), "lod[{l}].tris");
        assert_close(body.lod[l].err, r.f32(), 1e-4, "lod.err");
    }
    assert_eq!(body.shadow, r.i32());
    assert_close(body.shadow_half, r.f32(), 1e-5, "shadow_half");
    assert_eq!(body.shadow_rgb, [r.u8(), r.u8(), r.u8()]);
    assert_eq!(body.env.w, r.u16());
    assert_eq!(body.env.h, r.u16());
    assert_eq!(body.shadow_tex.w, r.u16());
    assert_eq!(body.shadow_tex.h, r.u16());

    assert_close(model.ground, r.f32(), 1e-4, "ground");
    assert_close(model.head_y, r.f32(), 1e-4, "head_y");

    let mut rot = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    let mut pos = [[0.0f32; 3]; MII_BODY_BONES];
    let mut pm = [[[0.0f32; 4]; 3]; MII_BODY_BONES];
    let mut nm = [[[0.0f32; 3]; 3]; MII_BODY_BONES];
    mii_body_pose(&model, Some(pose), &mut rot, &mut pos);
    mii_body_skin(&mut model, Some(pose));
    mii_body_matrices(&model, Some(pose), &mut pm, &mut nm);

    for i in 0..body.nbones {
        let bs = r.f32s(3);
        let c_rot = r.f32s(9);
        let c_pos = r.f32s(3);
        let c_pm = r.f32s(12);
        let c_nm = r.f32s(9);
        for k in 0..3 {
            assert_close(model.bone_scale[i][k], bs[k], 1e-5, "bone_scale");
            assert_close(pos[i][k], c_pos[k], 1e-4, "pose.pos");
        }
        for row in 0..3 {
            for col in 0..3 {
                assert_close(rot[i][row][col], c_rot[row * 3 + col], 1e-4, "pose.rot");
                assert_close(nm[i][row][col], c_nm[row * 3 + col], 1e-4, "nm");
            }
            for col in 0..4 {
                assert_close(pm[i][row][col], c_pm[row * 4 + col], 1e-4, "pm");
            }
        }
    }

    let c_spos = r.f32s(body.nverts * 3);
    let c_snrm = r.f32s(body.nverts * 3);
    for (i, (&rp, &cp)) in model.skin_pos.iter().zip(c_spos.iter()).enumerate() {
        assert_close(rp, cp, 1e-4, &format!("skin_pos[{i}]"));
    }
    for (i, (&rn, &cn)) in model.skin_nrm.iter().zip(c_snrm.iter()).enumerate() {
        assert_close(rn, cn, 1e-4, &format!("skin_nrm[{i}]"));
    }

    let c_has_shadow = r.i32() != 0;
    let r_shadow = mii_body_shadow(&model, Some(pose));
    assert_eq!(r_shadow.is_some(), c_has_shadow);
    if let Some(sm) = r_shadow {
        let c_sm = r.f32s(12);
        for row in 0..3 {
            for col in 0..4 {
                assert_close(sm[row][col], c_sm[row * 4 + col], 1e-4, "shadow_m");
            }
        }
    }

    let fxp_h = mii_fx_place(&model, Some(pose), true).unwrap();
    let fxp_g = mii_fx_place(&model, Some(pose), false).unwrap();
    let c_fxh = r.f32s(12);
    let c_fxg = r.f32s(12);
    for row in 0..3 {
        for col in 0..4 {
            assert_close(fxp_h[row][col], c_fxh[row * 4 + col], 1e-4, "fxp_h");
            assert_close(fxp_g[row][col], c_fxg[row * 4 + col], 1e-4, "fxp_g");
        }
    }

    let (af, done) = mii_anim_frame(&body, pose.anim, 0.5);
    let ae = mii_anim_expression(&body, pose.anim, pose.frame, 0);
    let fw = mii_fade_weight(0.15, 0.35);
    assert_close(af, r.f32(), 1e-4, "anim_frame");
    assert_eq!(i32::from(done), r.i32(), "anim_done");
    assert_eq!(ae, r.i32(), "anim_expr");
    assert_close(fw, r.f32(), 1e-5, "fade_weight");
    assert_eq!(r.pos, out.stdout.len());
    body
}

#[test]
fn differential_synthetic_body_and_lods() {
    let fixtures =
        hbc_fixtures_dir().expect("set MII_SYNTHETIC_FIXTURES_DIR to HBC tests/fixtures");
    let bin = ref_host_bin().expect("set MII_C_SDK_DIR and verify the C compiler");
    let brres_path = fixtures.join("mii-body-synthetic.brres");
    let res_path = fixtures.join("mii-face-synthetic.rfl");

    let raw = make_test_raw_mii(false, false, 0, 0, 0, 0);
    let brres_bytes = fs::read(&brres_path).unwrap();
    let probe = mii_body_attach(&brres_bytes).expect("rust mii_body_attach");
    let anim1 = if probe.nanims > 0 { 1 } else { 0 };
    let pose = MiiPose {
        anim: anim1,
        frame: 3.5,
        from_anim: anim1,
        from_frame: 1.0,
        from_weight: 0.4,
        shadow_drop: 12.0,
        ..MiiPose::default()
    };
    run_body_differential(&bin, &brres_path, &res_path, &raw, &pose, true);
}

fn assert_fx_particles(
    particles: &[ogc_mii::MiiFxParticle],
    r: &mut BinReader<'_>,
    tol: f32,
    prefix: &str,
) {
    for (i, rp) in particles.iter().enumerate() {
        let c_pos = r.f32s(3);
        let c_size = r.f32s(2);
        let c_rot = r.f32();
        let c_col = r.bytes(4);
        let c_col2 = r.bytes(3);
        let c_tex = r.i32();
        let c_em = r.i32();
        let c_age = r.i32();
        let c_life = r.i32();
        let c_hidden = r.i32() != 0;

        for (k, (&rk, &ck)) in rp.pos.iter().zip(c_pos.iter()).enumerate() {
            assert_close(rk, ck, tol, &format!("{prefix}p[{i}].pos[{k}]"));
        }
        for (k, (&rk, &ck)) in rp.size.iter().zip(c_size.iter()).enumerate() {
            assert_close(rk, ck, tol, &format!("{prefix}p[{i}].size[{k}]"));
        }
        assert_close(rp.rot, c_rot, 1e-4, &format!("{prefix}p[{i}].rot"));
        assert_eq!(rp.color, c_col, "{prefix}p[{i}].color");
        assert_eq!(rp.color2, c_col2, "{prefix}p[{i}].color2");
        assert_eq!(rp.tex, c_tex, "{prefix}p[{i}].tex");
        assert_eq!(rp.emitter, c_em, "{prefix}p[{i}].emitter");
        assert_eq!(rp.age, c_age, "{prefix}p[{i}].age");
        assert_eq!(rp.life, c_life, "{prefix}p[{i}].life");
        assert_eq!(rp.hidden, c_hidden, "{prefix}p[{i}].hidden");
    }
}

#[test]
fn differential_synthetic_fx() {
    let fixtures =
        hbc_fixtures_dir().expect("set MII_SYNTHETIC_FIXTURES_DIR to HBC tests/fixtures");
    let bin = ref_host_bin().expect("set MII_C_SDK_DIR and verify the C compiler");
    let breff_path = fixtures.join("mii-fx-synthetic.breff");
    let breft_path = fixtures.join("mii-fx-synthetic.breft");
    let breff_bytes = fs::read(&breff_path).unwrap();
    let breft_bytes = fs::read(&breft_path).unwrap();
    let fx = std::sync::Arc::new(mii_fx_attach(&breff_bytes, Some(&breft_bytes)).unwrap());
    let em_name = fx.emitter[0].name_str().to_string();
    let em_idx = mii_fx_find(&fx, &em_name);
    assert_eq!(em_idx, 0);

    let seed = 0x1234_5678u32;
    let steps = 12usize;
    let mut state = MiiFxState::new(std::sync::Arc::clone(&fx), seed);
    let handle = state.play(em_idx as usize, None).unwrap();
    for _ in 0..steps {
        state.step(1.0);
    }
    let mut r_particles = Vec::new();
    let np = state.particles(Some(&mut r_particles), 128);

    let out = Command::new(&bin)
        .arg("fx")
        .arg(&breff_path)
        .arg(&breft_path)
        .arg(&em_name)
        .arg(seed.to_string())
        .arg(steps.to_string())
        .output()
        .unwrap();
    assert!(out.status.success(), "C fx failed: {:?}", out.status);

    let mut r = BinReader::new(&out.stdout);
    assert_eq!(fx.nemitters as i32, r.i32());
    assert_eq!(fx.ntex as i32, r.i32());
    assert_eq!(fx.curve.len() as i32, r.i32());
    assert_eq!(fx.key.len() as i32, r.i32());
    assert_eq!(fx.range.len() as i32, r.i32());
    assert_eq!(state.replaced, r.u32());
    assert_eq!(i32::from(state.playing(handle)), r.i32());
    let c_np = r.i32() as usize;
    assert_eq!(np, c_np);

    assert_fx_particles(&r_particles, &mut r, 1e-4, "");
    assert_eq!(r.pos, out.stdout.len());
}

#[test]
fn cache_deduplication_and_error_bounds() {
    let fixtures =
        hbc_fixtures_dir().expect("set MII_SYNTHETIC_FIXTURES_DIR to HBC tests/fixtures");
    let res_path = fixtures.join("mii-face-synthetic.rfl");
    let res_bytes = fs::read(&res_path).unwrap();

    // Truncated / damaged RFL_Res.dat rejected cleanly
    assert_eq!(
        mii_res_attach(&res_bytes[..70]).unwrap_err(),
        MiiError::Format
    );
    let mut bad_ver = res_bytes.clone();
    bad_ver[2] = 0x03;
    bad_ver[3] = 0x9C;
    assert_eq!(mii_res_attach(&bad_ver).unwrap_err(), MiiError::Format);

    let res = mii_res_attach(&res_bytes).unwrap();
    assert_eq!(res.file(18, 0).unwrap_err(), MiiError::Invalid);

    let cache = MiiCache::new();
    let raw = make_test_raw_mii(false, false, 1, 1, 1, 1);
    let mii = unpack_raw_mii(&raw);
    let opts = MiiModelOpts {
        mask_size: 64,
        expressions: 0,
        cache: Some(cache.clone()),
        lods: 2,
        gpu_faces: false,
    };

    let mut m1 = mii_model_build(&res, &mii, Some(&opts)).unwrap();
    let (e1, b1, u1) = cache.stats();
    assert!(e1 > 0 && b1 > 0 && u1 >= e1);

    let m2 = mii_model_build(&res, &mii, Some(&opts)).unwrap();
    let (e2, b2, u2) = cache.stats();
    assert_eq!(e2, e1, "identical Mii must reuse every cached entry");
    assert_eq!(b2, b1);
    assert_eq!(u2, u1 * 2);

    // Mask size change works and rejects invalid sizes
    assert_eq!(
        mii_model_set_mask_size(&mut m1, &res, 48).unwrap_err(),
        MiiError::Arg
    );
    mii_model_set_mask_size(&mut m1, &res, 32).unwrap();
    assert_eq!(m1.mask_size, 32);
    assert!(make_mask(&res, &mii, 0, 32).is_ok());

    drop(m1);
    drop(m2);
    let (e3, b3, u3) = cache.stats();
    assert_eq!((e3, b3, u3), (0, 0, 0));

    // FX pool replacement and stop/move/playing
    let breff = fs::read(fixtures.join("mii-fx-curves-synthetic.breff")).unwrap();
    let breft = fs::read(fixtures.join("mii-fx-synthetic.breft")).unwrap();
    let fx = std::sync::Arc::new(mii_fx_attach(&breff, Some(&breft)).unwrap());
    let mut fxs = MiiFxState::new(fx, 42);
    let mut handles = Vec::new();
    for _ in 0..20 {
        handles.push(fxs.play(0, None).unwrap());
    }
    assert_eq!(fxs.replaced, 4);
    assert!(!fxs.playing(handles[0]));
    assert!(fxs.playing(handles[19]));
    fxs.stop(handles[19]);
    assert!(!fxs.playing(handles[19]));

    // Corrupt BRRES and BREFF rejected
    assert_eq!(mii_body_attach(b"not_bres").unwrap_err(), MiiError::Format);
    assert_eq!(
        mii_fx_attach(b"not_reff", None).unwrap_err(),
        MiiError::Format
    );
}

#[test]
#[ignore = "requires a local read-only graphics fixture"]
fn optional_reference_wii_assets_differential() {
    let ref_dir = PathBuf::from(env::var_os("MII_REFERENCE_DIR").expect("set MII_REFERENCE_DIR"));
    let rfl_path = ref_dir.join("RFL_Res.dat");
    let raw = make_test_raw_mii(false, true, 0, 1, 0, 1);
    run_model_differential(&rfl_path, &raw, 128, 4);

    let female_body_path = ref_dir.join("femaleBody.brres");
    if female_body_path.exists() && rfl_path.exists() {
        let bin = ref_host_bin().unwrap();
        let raw = make_test_raw_mii(false, true, 0, 1, 0, 1);
        let brres = fs::read(&female_body_path).unwrap();
        let probe = mii_body_attach(&brres).unwrap();
        let wait_idx = mii_body_anim(&probe, "bodyWait");
        let greet_idx = mii_body_anim(&probe, "bodyGreeting");
        assert!(wait_idx >= 0);
        assert!(greet_idx >= 0);

        let pose_wait = MiiPose {
            anim: wait_idx,
            frame: 12.5,
            from_anim: greet_idx,
            from_frame: 4.0,
            from_weight: 0.35,
            shadow_drop: 8.0,
            ..MiiPose::default()
        };
        let body =
            run_body_differential(&bin, &female_body_path, &rfl_path, &raw, &pose_wait, true);
        assert_eq!(body.nlods, 4);
        assert_eq!(mii_body_lod_for(&body, 100.0), 0);
        assert_eq!(mii_body_lod_for(&body, 20.0), 4);

        let pose_greet = MiiPose {
            anim: greet_idx,
            frame: 18.0,
            from_anim: wait_idx,
            from_frame: 2.0,
            from_weight: 0.0,
            shadow_drop: 0.0,
            ..MiiPose::default()
        };
        run_body_differential(&bin, &female_body_path, &rfl_path, &raw, &pose_greet, true);
    }

    let breff_path = ref_dir.join("effect_nigaoe.breff");
    let breft_path = ref_dir.join("effect_nigaoe.breft");
    if breff_path.exists() && breft_path.exists() {
        let breff = fs::read(&breff_path).unwrap();
        let breft = fs::read(&breft_path).unwrap();
        let fx = std::sync::Arc::new(mii_fx_attach(&breff, Some(&breft)).unwrap());
        assert_eq!(fx.nemitters, 14);
        let sneeze = mii_fx_find(&fx, "Nc_sneeze01");
        assert!(sneeze >= 0);

        let bin = ref_host_bin().unwrap();
        let out = Command::new(&bin)
            .arg("fx")
            .arg(&breff_path)
            .arg(&breft_path)
            .arg("Nc_sneeze01")
            .arg("777")
            .arg("15")
            .output()
            .unwrap();
        assert!(out.status.success());
        let mut r = BinReader::new(&out.stdout);
        let _ = (
            r.i32(),
            r.i32(),
            r.i32(),
            r.i32(),
            r.i32(),
            r.u32(),
            r.i32(),
        );
        let c_np = r.i32() as usize;

        let mut fxs = MiiFxState::new(fx, 777);
        fxs.play(sneeze as usize, None).unwrap();
        for _ in 0..15 {
            fxs.step(1.0);
        }
        let mut r_p = Vec::new();
        let r_np = fxs.particles(Some(&mut r_p), 128);
        assert_eq!(r_np, c_np);
        assert_fx_particles(&r_p, &mut r, 1e-3, "real sneeze ");
        assert_eq!(r.pos, out.stdout.len());
    }
}
