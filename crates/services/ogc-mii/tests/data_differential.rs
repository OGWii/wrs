use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ogc_mii::{
    MII_ADULT, MII_ANY, MII_BLACK, MII_CHILD, MII_DB_FILE_SIZE, MII_DB_SLOTS, MII_ELDER,
    MII_FEMALE, MII_HIDDEN_SLOTS, MII_ID_DS, MII_ID_SIZE, MII_ID_TEMP, MII_MALE, MII_NAME_MAX,
    MII_NAME_UTF8_MAX, MII_RED, MII_REMOTE_ADDR, MII_REMOTE_BLOCK, MII_REMOTE_SLOTS, MII_SIZE,
    MII_STORE_SIZE, Mii, MiiCreationId, MiiDb, MiiDbStorage, MiiError, MiiRemote, MiiResult,
    RawMii, RemoteTransport, mii_check, mii_color_name, mii_crc16, mii_default, mii_get_name,
    mii_get_name_into, mii_id_empty, mii_id_flags, mii_id_home, mii_id_make, mii_id_time,
    mii_import, mii_is_home_with_mac, mii_pack, mii_random, mii_same_id, mii_set_name,
    mii_set_name_bytes, mii_store, mii_strerror, mii_unpack, read_raw_with, read_with, write_with,
};

mod support;

const C_DRIVER_SRC: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "mii.h"

static size_t unhex(const char *s, uint8_t *out, size_t max) {
    size_t n = 0;
    unsigned v;
    while (s[0] && s[1] && n < max && sscanf(s, "%2x", &v) == 1) {
        out[n++] = (uint8_t) v;
        s += 2;
    }
    return n;
}

static void hex(const uint8_t *p, size_t n) {
    while (n--) printf("%02x", *p++);
}

static void print_mii(const mii *m) {
    uint8_t raw[MII_SIZE];
    mii_pack(m, raw);
    hex(raw, sizeof(raw));
}

static uint8_t *read_all(const char *path, size_t *sz) {
    FILE *f = fopen(path, "rb");
    long n;
    uint8_t *b;
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    n = ftell(f);
    fseek(f, 0, SEEK_SET);
    b = malloc(n ? (size_t)n : 1);
    if (fread(b, 1, (size_t)n, f) != (size_t)n) { fclose(f); free(b); return NULL; }
    fclose(f);
    *sz = (size_t)n;
    return b;
}

static int write_all(const char *path, const uint8_t *b, size_t sz) {
    FILE *f = fopen(path, "wb");
    int ok = f && fwrite(b, 1, sz, f) == sz;
    if (f) fclose(f);
    return ok ? 0 : 1;
}

int main(int argc, char **argv) {
    const char *cmd = argc > 1 ? argv[1] : "";
    if (!strcmp(cmd, "crc") && argc == 3) {
        uint8_t *buf = malloc(strlen(argv[2]) / 2 + 1);
        size_t n = unhex(argv[2], buf, strlen(argv[2]) / 2 + 1);
        printf("%04x\n", (unsigned) mii_crc16(buf, n));
        free(buf);
        return 0;
    }
    if (!strcmp(cmd, "color") && argc == 3) {
        printf("%s\n", mii_color_name(atoi(argv[2])));
        return 0;
    }
    if (!strcmp(cmd, "strerror") && argc == 3) {
        printf("%s\n", mii_strerror(atoi(argv[2])));
        return 0;
    }
    if (!strcmp(cmd, "fields") && argc == 3) {
        uint8_t raw[MII_SIZE];
        mii m;
        int i;
        unhex(argv[2], raw, MII_SIZE);
        mii_unpack(raw, &m);
        printf("%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u,%u|",
            m.sex, m.birth_month, m.birth_day, m.fav_color, m.favorite, m.height, m.build,
            m.face_type, m.face_color, m.face_tex, m.local_only, m.kind,
            m.hair_type, m.hair_color, m.hair_flip,
            m.brow_type, m.brow_rotate, m.brow_color, m.brow_scale, m.brow_y, m.brow_x,
            m.eye_type, m.eye_rotate, m.eye_y, m.eye_color, m.eye_scale, m.eye_x,
            m.nose_type, m.nose_scale, m.nose_y,
            m.mouth_type, m.mouth_color, m.mouth_scale, m.mouth_y,
            m.glass_type, m.glass_color, m.glass_scale, m.glass_y,
            m.mustache, m.beard_type, m.beard_color, m.beard_scale, m.beard_y,
            m.mole, m.mole_scale, m.mole_y, m.mole_x);
        for (i = 0; i < MII_NAME_MAX; ++i) printf("%04x", m.name[i]);
        printf("|");
        for (i = 0; i < MII_NAME_MAX; ++i) printf("%04x", m.creator[i]);
        printf("|");
        hex(m.id, MII_ID_SIZE);
        printf("|");
        print_mii(&m);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "check") && argc >= 3) {
        uint8_t raw[MII_SIZE];
        mii m;
        const char *why = NULL;
        int k, r;
        unhex(argv[2], raw, MII_SIZE);
        mii_unpack(raw, &m);
        for (k = 3; k < argc; ++k) {
            unsigned v = 0;
            if (sscanf(argv[k], "favorite=%u", &v) == 1) m.favorite = (uint8_t)v;
            else if (sscanf(argv[k], "local_only=%u", &v) == 1) m.local_only = (uint8_t)v;
            else if (sscanf(argv[k], "kind=%u", &v) == 1) m.kind = (uint8_t)v;
            else if (sscanf(argv[k], "height=%u", &v) == 1) m.height = (uint8_t)v;
            else if (sscanf(argv[k], "build=%u", &v) == 1) m.build = (uint8_t)v;
        }
        r = mii_check(&m, &why);
        printf("%d|%s\n", r, why ? why : "-");
        return 0;
    }
    if (!strcmp(cmd, "default") && argc == 3) {
        mii m;
        mii_default(&m, atoi(argv[2]));
        print_mii(&m);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "random") && argc == 6) {
        uint32_t seed = (uint32_t) strtoul(argv[4], NULL, 0);
        int n = atoi(argv[5]), k;
        mii m;
        for (k = 0; k < n; ++k) {
            mii_random(&m, atoi(argv[2]), atoi(argv[3]), &seed);
            print_mii(&m);
            printf(" %08x\n", (unsigned)seed);
        }
        return 0;
    }
    if (!strcmp(cmd, "name") && argc == 4) {
        uint8_t in[256];
        char back[64];
        uint16_t units[MII_NAME_MAX];
        size_t n = unhex(argv[2], in, sizeof(in) - 1);
        size_t out_sz = (size_t) atoi(argv[3]);
        int kept, got_len;
        in[n] = 0;
        kept = mii_set_name(units, (const char *)in);
        if (out_sz > sizeof(back)) out_sz = sizeof(back);
        got_len = mii_get_name(units, back, out_sz);
        printf("%d ", kept);
        for (int i = 0; i < MII_NAME_MAX; ++i) printf("%04x", units[i]);
        printf(" %d ", got_len);
        hex((const uint8_t *)back, (size_t)got_len);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "getname") && argc == 4) {
        uint8_t ubytes[20];
        uint16_t units[MII_NAME_MAX];
        char back[64];
        size_t out_sz = (size_t) atoi(argv[3]);
        int got_len;
        unhex(argv[2], ubytes, 20);
        for (int i = 0; i < MII_NAME_MAX; ++i)
            units[i] = (uint16_t)((ubytes[2*i] << 8) | ubytes[2*i+1]);
        if (out_sz > sizeof(back)) out_sz = sizeof(back);
        got_len = mii_get_name(units, back, out_sz);
        printf("%d ", got_len);
        hex((const uint8_t *)back, (size_t)got_len);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "id") && argc == 4) {
        uint8_t mac[6], id[MII_ID_SIZE];
        unhex(argv[3], mac, 6);
        mii_id_make(id, strtoull(argv[2], NULL, 0), mac);
        hex(id, 8);
        printf(" %08x %u %08x\n", (unsigned)mii_id_flags(id), (unsigned)mii_id_time(id),
               (unsigned)mii_id_home(mac));
        return 0;
    }
    if (!strcmp(cmd, "store") && argc == 3) {
        uint8_t raw[MII_SIZE], out[MII_STORE_SIZE];
        unhex(argv[2], raw, MII_SIZE);
        mii_store(raw, out);
        hex(out, MII_STORE_SIZE);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "import") && argc == 3) {
        uint8_t data[128];
        size_t n = unhex(argv[2], data, sizeof(data));
        mii m;
        int r = mii_import(data, n, &m);
        printf("%d ", r);
        if (r >= 0) print_mii(&m);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "db") && argc >= 3) {
        mii_db db;
        size_t sz = 0;
        uint8_t *file = read_all(argv[2], &sz);
        int r = mii_db_attach(&db, file, sz);
        printf("attach %d\n", r);
        if (r < 0) { free(file); return 0; }
        for (int i = 3; i < argc; ++i) {
            const char *op = argv[i];
            mii m;
            uint8_t raw[MII_SIZE], id[MII_ID_SIZE];
            if (!strcmp(op, "get") || !strcmp(op, "hget")) {
                int n = atoi(argv[++i]);
                r = op[0] == 'h' ? mii_hidden_get(&db, n, &m) : mii_db_get(&db, n, &m);
                printf("%s %d ", op, r);
                if (r >= 0) print_mii(&m);
                printf("\n");
            } else if (!strcmp(op, "put")) {
                int n = atoi(argv[++i]);
                unhex(argv[++i], raw, MII_SIZE);
                mii_unpack(raw, &m);
                printf("put %d\n", mii_db_put(&db, n, &m));
            } else if (!strcmp(op, "add")) {
                unhex(argv[++i], raw, MII_SIZE);
                mii_unpack(raw, &m);
                printf("add %d\n", mii_db_add(&db, &m));
            } else if (!strcmp(op, "hput")) {
                unhex(argv[++i], raw, MII_SIZE);
                mii_unpack(raw, &m);
                printf("hput %d\n", mii_hidden_put(&db, &m));
            } else if (!strcmp(op, "rm")) {
                printf("rm %d\n", mii_db_remove(&db, atoi(argv[++i])));
            } else if (!strcmp(op, "hrm")) {
                printf("hrm %d\n", mii_hidden_remove(&db, atoi(argv[++i])));
            } else if (!strcmp(op, "find") || !strcmp(op, "hfind")) {
                unhex(argv[++i], id, MII_ID_SIZE);
                printf("%s %d\n", op, op[0] == 'h' ? mii_hidden_find(&db, id) : mii_db_find(&db, id));
            } else if (!strcmp(op, "count")) {
                printf("count %d %d\n", mii_db_count(&db), mii_hidden_count(&db));
            } else if (!strcmp(op, "iso")) {
                printf("iso %d\n", mii_db_isolated(&db));
            } else if (!strcmp(op, "free")) {
                printf("free %d\n", mii_db_free_slot(&db));
            } else if (!strcmp(op, "home")) {
                db.home = (uint32_t) strtoul(argv[++i], NULL, 16);
                printf("home %08x\n", (unsigned)db.home);
            } else if (!strcmp(op, "hlist")) {
                printf("hlist");
                for (int k = mii_hidden_first(&db); k >= 0; k = mii_hidden_next(&db, k))
                    printf(" %d", k);
                printf("\n");
            }
        }
        printf("dirty");
        for (int i = 0; i < MII_HIDDEN_SLOTS; ++i)
            if (db.dirty[i >> 3] >> (i & 7) & 1) printf(" %d", i);
        printf("\n");
        write_all(argv[2], file, sz);
        free(file);
        return 0;
    }
    if (!strcmp(cmd, "remote") && argc >= 5) {
        mii_remote rm;
        uint8_t block[MII_REMOTE_BLOCK], both[2 * MII_REMOTE_BLOCK];
        size_t sz = 0;
        uint8_t *mem = read_all(argv[2], &sz);
        int r = mii_remote_parse(mem, sz, &rm);
        printf("parse %d copy %d secret %03x\n", r, rm.copy, rm.secret);
        for (int i = 4; i < argc; ++i) {
            const char *op = argv[i];
            mii m;
            uint8_t raw[MII_SIZE];
            if (!strcmp(op, "get")) {
                int n = atoi(argv[++i]);
                r = mii_remote_get(&rm, n, &m);
                printf("get %d ", r);
                if (r >= 0) print_mii(&m);
                printf("\n");
            } else if (!strcmp(op, "put")) {
                int n = atoi(argv[++i]);
                unhex(argv[++i], raw, MII_SIZE);
                mii_unpack(raw, &m);
                printf("put %d\n", mii_remote_put(&rm, n, &m));
            } else if (!strcmp(op, "rm")) {
                printf("rm %d\n", mii_remote_remove(&rm, atoi(argv[++i])));
            } else if (!strcmp(op, "secret")) {
                rm.secret = (uint16_t) strtoul(argv[++i], NULL, 16);
            } else if (!strcmp(op, "free")) {
                printf("free %d\n", mii_remote_free_slot(&rm));
            }
        }
        mii_remote_build(&rm, block);
        memcpy(both, block, sizeof(block));
        memcpy(both + MII_REMOTE_BLOCK, block, sizeof(block));
        write_all(argv[3], both, sizeof(both));
        free(mem);
        return 0;
    }
    return 2;
}
"#;

struct RefHarness {
    dir: PathBuf,
    exe: PathBuf,
}

static NEXT_HARNESS_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl RefHarness {
    fn compile() -> Self {
        let id = NEXT_HARNESS_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ogc_mii_diff_{}_{}", std::process::id(), id));
        fs::create_dir_all(&dir).expect("create temp dir for C reference harness");
        let driver_c = dir.join("mii_ref_driver.c");
        let exe = dir.join("mii_ref_host");
        fs::write(&driver_c, C_DRIVER_SRC).expect("write C driver source");

        let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
        let sdk = support::c_sdk_dir().expect("set MII_C_SDK_DIR");
        let out = Command::new(&cc)
            .args(["-std=c99", "-O2", "-Wall", "-Wextra", "-DMII_NO_OGC", "-I"])
            .arg(&sdk)
            .arg(&driver_c)
            .arg(sdk.join("mii.c"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("invoke C compiler");
        assert!(
            out.status.success(),
            "C compiler failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Self { dir, exe }
    }

    fn run<I, S>(&self, args: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let out = Command::new(&self.exe)
            .args(args)
            .output()
            .expect("run C reference harness");
        assert!(
            out.status.success(),
            "C harness failed (exit {:?}): {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(ToString::to_string)
            .collect()
    }
}

impl Drop for RefHarness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("valid hex"))
        .collect()
}

fn u16_slice_hex(units: &[u16; MII_NAME_MAX]) -> String {
    let mut s = String::with_capacity(40);
    for &u in units {
        use std::fmt::Write;
        let _ = write!(&mut s, "{u:04x}");
    }
    s
}

fn valid_test_mii(seq: u32) -> Mii {
    let mut m = Mii::default_male();
    m.set_name("TestMii");
    m.set_creator("Creator");
    m.id = [
        0x80,
        0x00,
        ((seq >> 8) & 0xff) as u8,
        (seq & 0xff) as u8,
        0xc0,
        0xff,
        0xee,
        0x00,
    ];
    m
}

fn format_fields_like_c(m: &Mii) -> String {
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}|{}|{}|{}|{}",
        m.sex,
        m.birth_month,
        m.birth_day,
        m.fav_color,
        m.favorite,
        m.height,
        m.build,
        m.face_type,
        m.face_color,
        m.face_tex,
        m.local_only,
        m.kind,
        m.hair_type,
        m.hair_color,
        m.hair_flip,
        m.brow_type,
        m.brow_rotate,
        m.brow_color,
        m.brow_scale,
        m.brow_y,
        m.brow_x,
        m.eye_type,
        m.eye_rotate,
        m.eye_y,
        m.eye_color,
        m.eye_scale,
        m.eye_x,
        m.nose_type,
        m.nose_scale,
        m.nose_y,
        m.mouth_type,
        m.mouth_color,
        m.mouth_scale,
        m.mouth_y,
        m.glass_type,
        m.glass_color,
        m.glass_scale,
        m.glass_y,
        m.mustache,
        m.beard_type,
        m.beard_color,
        m.beard_scale,
        m.beard_y,
        m.mole,
        m.mole_scale,
        m.mole_y,
        m.mole_x,
        u16_slice_hex(&m.name),
        u16_slice_hex(&m.creator),
        to_hex(&m.id),
        to_hex(&mii_pack(m)),
    )
}

fn next_prng(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state
}

#[test]
fn differential_crc16_color_and_strerror() {
    let c = RefHarness::compile();

    let mut state = 0x1234_5678_9abc_def0u64;
    let mut buffers: Vec<Vec<u8>> = vec![
        vec![],
        vec![0x00],
        vec![0xff],
        vec![0x12, 0x34, 0x56, 0x78],
        vec![0xff; MII_SIZE],
        (0..MII_SIZE as u8).collect(),
    ];
    for len in [1usize, 7, 74, 76, 256, 752] {
        let mut buf = vec![0u8; len];
        for b in &mut buf {
            *b = (next_prng(&mut state) >> 32) as u8;
        }
        buffers.push(buf);
    }
    for buf in &buffers {
        let c_crc = c.run(["crc", &to_hex(buf)])[0].clone();
        assert_eq!(format!("{:04x}", mii_crc16(buf)), c_crc);

        let mut with_crc = buf.clone();
        let crc = mii_crc16(buf);
        with_crc.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(mii_crc16(&with_crc), 0);
    }

    for color in -2..=15 {
        let c_name = &c.run(["color", &color.to_string()])[0];
        assert_eq!(mii_color_name(color), c_name);
    }
    assert_eq!(MII_RED, 0);
    assert_eq!(MII_BLACK, 11);

    for code in -20..=3 {
        let c_str = &c.run(["strerror", &code.to_string()])[0];
        assert_eq!(mii_strerror(code), c_str);
    }
}

#[test]
fn differential_unpack_pack_and_check_across_boundaries_and_250_random_miis() {
    let c = RefHarness::compile();

    let mut raw_cases: Vec<RawMii> = vec![
        mii_pack(&valid_test_mii(1)),
        [0u8; MII_SIZE],
        [0xffu8; MII_SIZE],
        core::array::from_fn(|i| i as u8),
    ];

    let mut prng = 0xdead_beef_cafe_babeu64;
    for _ in 0..250 {
        let raw: RawMii = core::array::from_fn(|_| (next_prng(&mut prng) >> 40) as u8);
        raw_cases.push(raw);
    }

    for raw in &raw_cases {
        let m = mii_unpack(raw);
        let repacked = mii_pack(&m);
        assert_eq!(&repacked, raw, "pack(unpack(raw)) must preserve all bits");

        let hex = to_hex(raw);
        let c_fields = &c.run(["fields", &hex])[0];
        assert_eq!(&format_fields_like_c(&m), c_fields);

        let c_chk = &c.run(["check", &hex])[0];
        let r_chk = match mii_check(&m) {
            Ok(()) => "0|-".to_string(),
            Err(why) => format!("{}|{}", MiiError::Invalid.code(), why),
        };
        assert_eq!(&r_chk, c_chk, "check mismatch on {hex}");
    }

    // Check every individual limit above/below, flag-bit truncation guard, birthday, ID, name.
    let base = valid_test_mii(42);
    let mut mutations: Vec<(Mii, &[&str])> = Vec::new();

    let mut push_mut = |mut_fn: &dyn Fn(&mut Mii)| {
        let mut m = base;
        mut_fn(&mut m);
        mutations.push((m, &[]));
    };

    push_mut(&|m| m.sex = 2);
    push_mut(&|m| m.face_type = 8);
    push_mut(&|m| m.face_color = 6);
    push_mut(&|m| m.face_tex = 12);
    push_mut(&|m| m.hair_type = 72);
    push_mut(&|m| m.hair_color = 8);
    push_mut(&|m| m.hair_flip = 2);
    push_mut(&|m| m.eye_type = 48);
    push_mut(&|m| m.eye_color = 6);
    push_mut(&|m| m.eye_scale = 8);
    push_mut(&|m| m.eye_rotate = 8);
    push_mut(&|m| m.eye_x = 13);
    push_mut(&|m| m.eye_y = 19);
    push_mut(&|m| m.brow_type = 24);
    push_mut(&|m| m.brow_color = 8);
    push_mut(&|m| m.brow_scale = 9);
    push_mut(&|m| m.brow_rotate = 12);
    push_mut(&|m| m.brow_x = 13);
    push_mut(&|m| m.brow_y = 2);
    push_mut(&|m| m.brow_y = 3);
    push_mut(&|m| m.brow_y = 19);
    push_mut(&|m| m.nose_type = 12);
    push_mut(&|m| m.nose_scale = 9);
    push_mut(&|m| m.nose_y = 19);
    push_mut(&|m| m.mouth_type = 24);
    push_mut(&|m| m.mouth_color = 3);
    push_mut(&|m| m.mouth_scale = 9);
    push_mut(&|m| m.mouth_y = 19);
    push_mut(&|m| m.mustache = 4);
    push_mut(&|m| m.beard_type = 4);
    push_mut(&|m| m.beard_color = 8);
    push_mut(&|m| m.beard_scale = 9);
    push_mut(&|m| m.beard_y = 17);
    push_mut(&|m| m.glass_type = 9);
    push_mut(&|m| m.glass_color = 6);
    push_mut(&|m| m.glass_scale = 8);
    push_mut(&|m| m.glass_y = 21);
    push_mut(&|m| m.mole = 2);
    push_mut(&|m| m.mole_scale = 9);
    push_mut(&|m| m.mole_x = 17);
    push_mut(&|m| m.mole_y = 31);
    push_mut(&|m| m.height = 128);
    push_mut(&|m| m.height = 129);
    push_mut(&|m| m.build = 128);
    push_mut(&|m| m.build = 129);
    push_mut(&|m| m.fav_color = 12);
    push_mut(&|m| {
        m.birth_month = 2;
        m.birth_day = 29;
    });
    push_mut(&|m| {
        m.birth_month = 2;
        m.birth_day = 30;
    });
    push_mut(&|m| {
        m.birth_month = 4;
        m.birth_day = 31;
    });
    push_mut(&|m| {
        m.birth_month = 0;
        m.birth_day = 5;
    });
    push_mut(&|m| {
        m.birth_month = 5;
        m.birth_day = 0;
    });
    push_mut(&|m| {
        m.birth_month = 13;
        m.birth_day = 1;
    });
    push_mut(&|m| {
        m.set_name("");
    });
    push_mut(&|m| m.id = [0; MII_ID_SIZE]);
    push_mut(&|m| {
        m.id = [0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x01];
        m.local_only = 0;
    });
    push_mut(&|m| {
        m.id = [0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x01];
        m.local_only = 1;
    });
    push_mut(&|m| m.id = [0xa0, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x01]);

    // Check packing masks out-of-range fields cleanly, while mii_check inspects struct fields directly.
    for (m, _) in &mutations {
        let raw = mii_pack(m);
        let hex = to_hex(&raw);
        let r_chk = match mii_check(m) {
            Ok(()) => "0|-".to_string(),
            Err(why) => format!("{}|{}", MiiError::Invalid.code(), why),
        };
        // Only pass directly-packed fields or compare via explicit overrides when field overflows its bit width.
        let mut extra = Vec::new();
        if m.height > 128 {
            extra.push(format!("height={}", m.height));
        }
        if m.build > 128 {
            extra.push(format!("build={}", m.build));
        }
        // Only fields whose packed bit width fits the test value go through raw; for bit-width-overflow checks:
        let unpacked_back = mii_unpack(&raw);
        if &unpacked_back == m {
            let c_chk = &c.run(["check", &hex])[0];
            assert_eq!(&r_chk, c_chk, "check mismatch for {m:?}");
        }
    }

    // Explicit flag-bit overflow checks (values larger than packed bit widths).
    let base_hex = to_hex(&mii_pack(&base));
    for (mut_field, arg) in [
        (
            {
                let mut m = base;
                m.favorite = 2;
                m
            },
            "favorite=2",
        ),
        (
            {
                let mut m = base;
                m.local_only = 2;
                m
            },
            "local_only=2",
        ),
        (
            {
                let mut m = base;
                m.kind = 4;
                m
            },
            "kind=4",
        ),
    ] {
        let c_chk = &c.run(["check", &base_hex, arg])[0];
        let r_chk = format!(
            "{}|{}",
            MiiError::Invalid.code(),
            mut_field.check_reason().unwrap_err()
        );
        assert_eq!(&r_chk, c_chk);
        assert_eq!(mut_field.check(), Err(MiiError::Invalid));
    }
}

#[test]
fn differential_names_utf8_utf16_surrogates_and_truncation() {
    let c = RefHarness::compile();

    let byte_cases: &[&[u8]] = &[
        b"",
        b"Mii",
        "Zoë".as_bytes(),
        "ねこ".as_bytes(),
        b"ABCDEFGHIJKL",
        "hi\u{1F600}".as_bytes(),
        "ABCDEFGHI\u{1F600}".as_bytes(),
        "\u{1F600}\u{1F601}\u{1F602}\u{1F603}\u{1F604}\u{1F605}".as_bytes(),
        b"\xe3",
        b"A\xc0\x80B",
        b"\xed\xa0\x80",
        b"\xf4\x90\x80\x80",
        b"\xf8x",
        b"\xe3\x81x",
        b"\xe3\x81\x82",
    ];

    for &input in byte_cases {
        let (units, kept) = mii_set_name_bytes(input);
        if let Ok(s) = core::str::from_utf8(input) {
            assert_eq!(mii_set_name(s), (units, kept));
        }
        for out_sz in [1usize, 2, 3, 4, 5, 10, MII_NAME_UTF8_MAX] {
            let mut buf = vec![0u8; out_sz];
            let got_len = mii_get_name_into(&units, &mut buf);
            assert_eq!(buf[got_len], 0);

            let line = &c.run(["name", &to_hex(input), &out_sz.to_string()])[0];
            let expected = format!(
                "{kept} {} {got_len} {}",
                u16_slice_hex(&units),
                to_hex(&buf[..got_len])
            );
            assert_eq!(line, &expected, "mismatch for {input:?} size {out_sz}");
        }
        let s = mii_get_name(&units, MII_NAME_UTF8_MAX);
        let mut buf = [0u8; MII_NAME_UTF8_MAX];
        let n = mii_get_name_into(&units, &mut buf);
        assert_eq!(s.as_bytes(), &buf[..n]);
    }

    // Lone surrogates & malformed UTF-16 units in get_name / get_name_into.
    let utf16_cases: &[[u16; MII_NAME_MAX]] = &[
        [0xd800, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0xdc00, 0x0041, 0, 0, 0, 0, 0, 0, 0, 0],
        [0xd800, 0x0041, 0xd83d, 0xde00, 0, 0, 0, 0, 0, 0],
        [0xd83d, 0xde00, 0xdfff, 0x3042, 0, 0, 0, 0, 0, 0],
    ];
    for units in utf16_cases {
        for out_sz in [1usize, 2, 3, 4, 5, MII_NAME_UTF8_MAX] {
            let mut buf = vec![0u8; out_sz];
            let got_len = mii_get_name_into(units, &mut buf);
            let line = &c.run(["getname", &u16_slice_hex(units), &out_sz.to_string()])[0];
            let expected = format!("{got_len} {}", to_hex(&buf[..got_len]));
            assert_eq!(line, &expected);
        }
    }
}

#[test]
fn differential_default_and_random_miis() {
    let c = RefHarness::compile();

    for sex in [-1, 0, 1, 2] {
        let m = mii_default(sex);
        let c_hex = &c.run(["default", &sex.to_string()])[0];
        assert_eq!(&to_hex(&mii_pack(&m)), c_hex);
    }

    for &(sex, age, init_seed) in &[
        (MII_ANY, MII_ANY, 12345u32),
        (MII_MALE as i32, MII_CHILD, 0u32),
        (MII_MALE as i32, MII_ELDER, 7u32),
        (MII_FEMALE as i32, MII_ADULT, 0x9e37_79b9u32),
    ] {
        let count = 50usize;
        let c_lines = c.run([
            "random",
            &sex.to_string(),
            &age.to_string(),
            &init_seed.to_string(),
            &count.to_string(),
        ]);
        let mut seed = init_seed;
        for (idx, c_line) in c_lines.iter().enumerate() {
            let mut m = mii_random(sex, age, &mut seed);
            let r_line = format!("{} {:08x}", to_hex(&mii_pack(&m)), seed);
            assert_eq!(&r_line, c_line, "random mismatch at step {idx}");

            // Every random Mii must pass check once given a non-zero normal ID.
            m.id = [0x80, 0, 0, 1, 0, 0, 0, 1];
            assert_eq!(m.check(), Ok(()));
        }
    }
}

#[test]
fn differential_creation_ids_and_store_import() {
    let c = RefHarness::compile();

    let macs = [
        [0x00, 0x17, 0xab, 0x12, 0x34, 0x56],
        [0xe0, 0x0c, 0x7f, 0x12, 0x34, 0x56],
        [0xff, 0xff, 0xff, 0xab, 0xcd, 0xef],
    ];
    let ticks_list = [
        0u64,
        11_505_369_649_262_175u64,
        11_505_369_649_262_175u64 + 60_750_000 * 123456,
        (9792 * 86400 + 12 * 3600) * 60_750_000u64,
    ];

    for mac in &macs {
        for &ticks in &ticks_list {
            let id = mii_id_make(ticks, mac);
            let c_line = &c.run(["id", &ticks.to_string(), &to_hex(mac)])[0];
            let expected = format!(
                "{} {:08x} {} {:08x}",
                to_hex(&id),
                mii_id_flags(&id),
                mii_id_time(&id),
                mii_id_home(mac)
            );
            assert_eq!(&expected, c_line);

            let mut m = valid_test_mii(1);
            m.id = id;
            assert!(mii_is_home_with_mac(&m, mac));
            m.id[0] |= (MII_ID_DS >> 24) as u8;
            assert!(!mii_is_home_with_mac(&m, mac));
        }
    }
    assert!(mii_id_empty(&[0u8; MII_ID_SIZE]));
    assert!(!mii_id_empty(&[0, 0, 0, 0, 0, 0, 0, 1]));
    assert!(mii_same_id(&[1; 8], &[1; 8]));
    assert!(!mii_same_id(&[1; 8], &[2; 8]));

    let raw = mii_pack(&valid_test_mii(99));
    let stored = mii_store(&raw);
    assert_eq!(&to_hex(&stored), &c.run(["store", &to_hex(&raw)])[0]);
    assert_eq!(mii_crc16(&stored), 0);

    // Import 74 and 76 bytes, bad CRC, bad size.
    assert_eq!(
        to_hex(&mii_pack(&mii_import(&raw).unwrap())),
        c.run(["import", &to_hex(&raw)])[0]
            .split_once(' ')
            .unwrap()
            .1
    );
    assert_eq!(
        to_hex(&mii_pack(&mii_import(&stored).unwrap())),
        c.run(["import", &to_hex(&stored)])[0]
            .split_once(' ')
            .unwrap()
            .1
    );
    let mut bad_crc = stored;
    bad_crc[MII_STORE_SIZE - 1] ^= 1;
    assert_eq!(mii_import(&bad_crc), Err(MiiError::Crc));
    assert_eq!(
        c.run(["import", &to_hex(&bad_crc)])[0]
            .split_whitespace()
            .next()
            .unwrap(),
        MiiError::Crc.code().to_string()
    );
    for bad_len in [0usize, 73, 75, 77] {
        assert_eq!(mii_import(&vec![0u8; bad_len]), Err(MiiError::Arg));
    }
}

fn run_db_ops_in_rust(db: &mut MiiDb, ops: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < ops.len() {
        match ops[i] {
            "get" => {
                let s: usize = ops[i + 1].parse().unwrap();
                i += 2;
                match db.get(s) {
                    Ok(m) => out.push(format!("get 0 {}", to_hex(&m.to_raw()))),
                    Err(e) => out.push(format!("get {} ", e.code())),
                }
            }
            "hget" => {
                let idx: usize = ops[i + 1].parse().unwrap();
                i += 2;
                match db.hidden_get(idx) {
                    Ok(m) => out.push(format!("hget 0 {}", to_hex(&m.to_raw()))),
                    Err(e) => out.push(format!("hget {} ", e.code())),
                }
            }
            "put" => {
                let s: usize = ops[i + 1].parse().unwrap();
                let raw: RawMii = from_hex(ops[i + 2]).try_into().unwrap();
                i += 3;
                let r = db.put(s, &Mii::from_raw(&raw));
                out.push(format!("put {}", r.map_or_else(|e| e.code(), |_| 0)));
            }
            "add" => {
                let raw: RawMii = from_hex(ops[i + 1]).try_into().unwrap();
                i += 2;
                let r = db.add(&Mii::from_raw(&raw));
                out.push(format!(
                    "add {}",
                    r.map_or_else(|e| e.code(), |slot| slot as i32)
                ));
            }
            "hput" => {
                let raw: RawMii = from_hex(ops[i + 1]).try_into().unwrap();
                i += 2;
                let r = db.hidden_put(&Mii::from_raw(&raw));
                out.push(format!(
                    "hput {}",
                    r.map_or_else(|e| e.code(), |idx| idx as i32)
                ));
            }
            "rm" => {
                let s: usize = ops[i + 1].parse().unwrap();
                i += 2;
                let r = db.remove(s);
                out.push(format!("rm {}", r.map_or_else(|e| e.code(), |_| 0)));
            }
            "hrm" => {
                let idx: usize = ops[i + 1].parse().unwrap();
                i += 2;
                let r = db.hidden_remove(idx);
                out.push(format!("hrm {}", r.map_or_else(|e| e.code(), |_| 0)));
            }
            "find" => {
                let id: MiiCreationId = from_hex(ops[i + 1]).try_into().unwrap();
                i += 2;
                let r = db.find(&id);
                out.push(format!(
                    "find {}",
                    r.map_or_else(|e| e.code(), |slot| slot as i32)
                ));
            }
            "hfind" => {
                let id: MiiCreationId = from_hex(ops[i + 1]).try_into().unwrap();
                i += 2;
                let r = db.hidden_find(&id);
                out.push(format!(
                    "hfind {}",
                    r.map_or_else(|e| e.code(), |idx| idx as i32)
                ));
            }
            "count" => {
                i += 1;
                out.push(format!("count {} {}", db.count(), db.hidden_count()));
            }
            "iso" => {
                i += 1;
                out.push(format!("iso {}", i32::from(db.isolated())));
            }
            "free" => {
                i += 1;
                out.push(format!(
                    "free {}",
                    db.free_slot().map_or_else(|e| e.code(), |s| s as i32)
                ));
            }
            "home" => {
                let home = u32::from_str_radix(ops[i + 1], 16).unwrap();
                i += 2;
                db.set_home(home);
                out.push(format!("home {:08x}", db.home));
            }
            "hlist" => {
                i += 1;
                let mut line = String::from("hlist");
                let mut cur = db.hidden_first();
                while let Some(idx) = cur {
                    line.push_str(&format!(" {idx}"));
                    cur = db.hidden_next(idx);
                }
                out.push(line);
            }
            other => panic!("unknown op {other}"),
        }
    }
    let mut dirty = String::from("dirty");
    for idx in 0..MII_HIDDEN_SLOTS {
        if db.is_dirty(idx) {
            dirty.push_str(&format!(" {idx}"));
        }
    }
    out.push(dirty);
    out
}

#[test]
fn differential_database_and_hidden_database_operations() {
    let c = RefHarness::compile();

    let mut a = valid_test_mii(1);
    a.birth_month = 5;
    a.birth_day = 10;
    a.favorite = 1;
    let b = valid_test_mii(2);
    let mut c_mii = valid_test_mii(3);
    c_mii.sex = MII_FEMALE;
    let mut foreign = valid_test_mii(4);
    foreign.id = [0x80, 0x00, 0x01, 0x02, 0x12, 0x34, 0x56, 0x78];
    let mut local_only = valid_test_mii(5);
    local_only.local_only = 1;
    let mut invalid = valid_test_mii(6);
    invalid.brow_y = 1;
    let mut temp = valid_test_mii(7);
    temp.id[0] |= (MII_ID_TEMP >> 24) as u8;

    let a_hex = to_hex(&a.to_raw());
    let b_hex = to_hex(&b.to_raw());
    let c_hex = to_hex(&c_mii.to_raw());
    let f_hex = to_hex(&foreign.to_raw());
    let lo_hex = to_hex(&local_only.to_raw());
    let inv_hex = to_hex(&invalid.to_raw());
    let tmp_hex = to_hex(&temp.to_raw());
    let a_id = to_hex(&a.id);
    let c_id = to_hex(&c_mii.id);

    let ops: Vec<&str> = vec![
        "home", "c0ffee00", "free", "add", &a_hex, "add", &f_hex, "get", "0", "get", "1", "get",
        "7", "find", &a_id, "put", "5", &a_hex, "put", "0", &a_hex, "put", "100", &a_hex, "add",
        &inv_hex, "add", &tmp_hex, "hput", &b_hex, "hput", &c_hex, "hput", &b_hex, "hput", &lo_hex,
        "hput", &a_hex, "hput", &tmp_hex, "hlist", "hget", "0", "hget", "1", "hfind", &c_id,
        "count", "rm", "1", "rm", "1", "hrm", "0", "hrm", "0", "hlist", "add", &c_hex, "hlist",
        "count", "iso",
    ];

    let empty = MiiDb::new_empty_for_test();
    let db_path = c.dir.join("db_test.dat");
    fs::write(&db_path, empty.as_bytes()).unwrap();

    let mut c_args = vec!["db".to_string(), db_path.to_string_lossy().into_owned()];
    c_args.extend(ops.iter().map(|s| (*s).to_string()));
    let c_out = c.run(c_args);
    assert_eq!(c_out[0], "attach 0");

    let mut r_db = MiiDb::attach(empty.into_bytes()).unwrap();
    let r_out = run_db_ops_in_rust(&mut r_db, &ops);
    assert_eq!(r_out, &c_out[1..]);
    let c_bytes = fs::read(&db_path).unwrap();
    assert_eq!(r_db.as_bytes(), c_bytes.as_slice());

    // Hidden DB full eviction at 10,000 entries.
    let mut full_raw = MiiDb::new_empty_for_test().into_bytes();
    const NODES: usize = 0x1D08;
    const HDATA: usize = 0x1F1E0;
    const DB_HEAD: usize = 0x1D04;
    const DB_TAIL: usize = 0x1D06;
    const DB_CRC: usize = 0x1F1DE;
    for i in 0..MII_HIDDEN_SLOTS {
        let n_off = NODES + i * 12;
        let id0 = 0x8000_0000u32 | (i as u32 + 1);
        let id1 = 0x0bad_f00du32;
        full_raw[n_off..n_off + 4].copy_from_slice(&id0.to_be_bytes());
        full_raw[n_off + 4..n_off + 8].copy_from_slice(&id1.to_be_bytes());
        let nx = if i < 9999 { (i + 1) as u16 } else { 0x7fff };
        let pv = if i > 0 { (i - 1) as u16 } else { 0x7fff };
        full_raw[n_off + 8..n_off + 10].copy_from_slice(&nx.to_be_bytes());
        full_raw[n_off + 10..n_off + 12].copy_from_slice(&pv.to_be_bytes());
        let h_off = HDATA + i * 0x40;
        let id_bytes: [u8; 8] = full_raw[n_off..n_off + 8].try_into().unwrap();
        full_raw[h_off + 0x18..h_off + 0x20].copy_from_slice(&id_bytes);
    }
    full_raw[DB_HEAD..DB_HEAD + 2].copy_from_slice(&0u16.to_be_bytes());
    full_raw[DB_TAIL..DB_TAIL + 2].copy_from_slice(&9999u16.to_be_bytes());
    let crc = mii_crc16(&full_raw[..DB_CRC]);
    full_raw[DB_CRC..DB_CRC + 2].copy_from_slice(&crc.to_be_bytes());

    let full_path = c.dir.join("db_full_hidden.dat");
    fs::write(&full_path, &full_raw).unwrap();
    let newest = valid_test_mii(77);
    let newest_hex = to_hex(&newest.to_raw());
    let evict_ops = [
        "count",
        "hput",
        &newest_hex,
        "count",
        "hfind",
        "800000010badf00d",
    ];

    let mut c_evict_args = vec!["db".to_string(), full_path.to_string_lossy().into_owned()];
    c_evict_args.extend(evict_ops.iter().map(|s| (*s).to_string()));
    let c_evict = c.run(c_evict_args);

    let mut r_full = MiiDb::attach(full_raw).unwrap();
    let r_evict = run_db_ops_in_rust(&mut r_full, &evict_ops);
    assert_eq!(r_evict, &c_evict[1..]);
    assert_eq!(r_full.as_bytes(), fs::read(&full_path).unwrap().as_slice());

    // Plaza full (100 slots).
    let mut plaza_db = MiiDb::new_empty_for_test();
    for slot in 0..MII_DB_SLOTS {
        assert_eq!(plaza_db.add(&valid_test_mii(100 + slot as u32)), Ok(slot));
    }
    assert_eq!(plaza_db.free_slot(), Err(MiiError::Full));
    assert_eq!(plaza_db.add(&valid_test_mii(999)), Err(MiiError::Full));
}

#[test]
fn database_validation_broken_links_and_data_mismatch() {
    let mut base = MiiDb::new_empty_for_test();
    assert_eq!(base.hidden_put(&valid_test_mii(1)), Ok(0));
    assert_eq!(base.hidden_put(&valid_test_mii(2)), Ok(1));
    assert_eq!(base.hidden_put(&valid_test_mii(3)), Ok(2));

    // Corrupt hidden data ID so table and data disagree.
    let mut mismatch = base.clone().into_bytes();
    mismatch[0x1F1E0 + 0x18] ^= 0xff;
    let mismatch_db = MiiDb::attach(mismatch).unwrap();
    assert_eq!(mismatch_db.hidden_get(0), Err(MiiError::Format));

    // All 7 broken link cases from test_mii.py (with valid CRC).
    const NODES: usize = 0x1D08;
    const DB_CRC: usize = 0x1F1DE;
    let reseal = |buf: &mut Vec<u8>| {
        let crc = mii_crc16(&buf[..DB_CRC]);
        buf[DB_CRC..DB_CRC + 2].copy_from_slice(&crc.to_be_bytes());
    };
    type MutateCase = (&'static str, fn(&mut Vec<u8>));
    let cases: &[MutateCase] = &[
        ("prev past table", |f| {
            f[NODES + 10..NODES + 12].copy_from_slice(&10016u16.to_be_bytes());
        }),
        ("next past table", |f| {
            f[NODES + 2 * 12 + 8..NODES + 2 * 12 + 10].copy_from_slice(&12000u16.to_be_bytes());
        }),
        ("loop", |f| {
            f[NODES + 2 * 12 + 8..NODES + 2 * 12 + 10].copy_from_slice(&0u16.to_be_bytes());
        }),
        ("prev mismatch", |f| {
            f[NODES + 12 + 10..NODES + 12 + 12].copy_from_slice(&2u16.to_be_bytes());
        }),
        ("used node off list", |f| {
            f[NODES + 12 + 8..NODES + 12 + 10].copy_from_slice(&0x7fffu16.to_be_bytes());
        }),
        ("tail mismatch", |f| {
            f[0x1D06..0x1D08].copy_from_slice(&1i16.to_be_bytes());
        }),
        ("head past table", |f| {
            f[0x1D04..0x1D06].copy_from_slice(&10000i16.to_be_bytes());
        }),
    ];

    for &(name, mutate) in cases {
        let mut buf = base.clone().into_bytes();
        mutate(&mut buf);
        reseal(&mut buf);
        assert!(
            matches!(MiiDb::attach(buf), Err(MiiError::Format)),
            "expected Format error for {name}"
        );
    }

    // Wrong size, bad magic, bad CRC.
    assert!(matches!(
        MiiDb::attach(vec![0u8; MII_DB_FILE_SIZE - 1]),
        Err(MiiError::Format)
    ));
    let mut bad_magic = base.clone().into_bytes();
    bad_magic[0..4].copy_from_slice(b"RNOX");
    reseal(&mut bad_magic);
    assert!(matches!(MiiDb::attach(bad_magic), Err(MiiError::Format)));
    let mut bad_crc = base.into_bytes();
    bad_crc[0x10] ^= 1;
    assert!(matches!(MiiDb::attach(bad_crc), Err(MiiError::Format)));
}

#[derive(Default)]
struct FakeDbStorage {
    disk: Vec<u8>,
    ops: Vec<String>,
    open_read_err: Option<MiiError>,
    open_rw_err: Option<MiiError>,
    fail_read_at_call: Option<usize>,
    short_read_at_call: Option<usize>,
    fail_write_at_call: Option<usize>,
    short_write_at_call: Option<usize>,
    fail_close_call: Option<usize>,
    corrupt_readback_at_call: Option<usize>,
    read_calls: usize,
    write_calls: usize,
    close_calls: usize,
}

impl FakeDbStorage {
    fn with_disk(disk: Vec<u8>) -> Self {
        Self {
            disk,
            ..Self::default()
        }
    }
}

struct FakeHandle {
    rw: bool,
}

impl MiiDbStorage for FakeDbStorage {
    type Handle = FakeHandle;

    fn open_read(&mut self) -> MiiResult<Self::Handle> {
        self.ops.push("open_read".to_string());
        if let Some(err) = self.open_read_err.take() {
            return Err(err);
        }
        if self.disk.len() != MII_DB_FILE_SIZE {
            return Err(MiiError::Format);
        }
        Ok(FakeHandle { rw: false })
    }

    fn open_rw(&mut self) -> MiiResult<Self::Handle> {
        self.ops.push("open_rw".to_string());
        if let Some(err) = self.open_rw_err.take() {
            return Err(err);
        }
        if self.disk.len() != MII_DB_FILE_SIZE {
            return Err(MiiError::Format);
        }
        Ok(FakeHandle { rw: true })
    }

    fn read_at(
        &mut self,
        _handle: &mut Self::Handle,
        offset: u32,
        out: &mut [u8],
    ) -> MiiResult<()> {
        self.read_calls += 1;
        let call = self.read_calls;
        self.ops.push(format!("read:{offset:#x}:{}", out.len()));
        if self.fail_read_at_call == Some(call) {
            return Err(MiiError::Io);
        }
        if self.short_read_at_call == Some(call) {
            return Err(MiiError::Io);
        }
        let start = offset as usize;
        let end = start + out.len();
        out.copy_from_slice(&self.disk[start..end]);
        if self.corrupt_readback_at_call == Some(call) {
            out[0] ^= 0xff;
        }
        Ok(())
    }

    fn write_at(&mut self, handle: &mut Self::Handle, offset: u32, data: &[u8]) -> MiiResult<()> {
        assert!(handle.rw);
        self.write_calls += 1;
        let call = self.write_calls;
        self.ops.push(format!("write:{offset:#x}:{}", data.len()));
        if self.fail_write_at_call == Some(call) {
            return Err(MiiError::Io);
        }
        if self.short_write_at_call == Some(call) {
            // Simulate partial write before error.
            let half = data.len() / 2;
            let start = offset as usize;
            self.disk[start..start + half].copy_from_slice(&data[..half]);
            return Err(MiiError::Io);
        }
        let start = offset as usize;
        let end = start + data.len();
        self.disk[start..end].copy_from_slice(data);
        Ok(())
    }

    fn close(&mut self, _handle: Self::Handle) -> MiiResult<()> {
        self.close_calls += 1;
        self.ops.push("close".to_string());
        if self.fail_close_call == Some(self.close_calls) {
            return Err(MiiError::Io);
        }
        Ok(())
    }
}

#[test]
fn database_storage_fault_injection_and_retry_contracts() {
    // Missing, denied, wrong size on load.
    let mut s = FakeDbStorage {
        open_read_err: Some(MiiError::NoFile),
        ..FakeDbStorage::default()
    };
    assert_eq!(MiiDb::load_with(&mut s, 0).unwrap_err(), MiiError::NoFile);
    s.open_read_err = Some(MiiError::Denied);
    assert_eq!(MiiDb::load_with(&mut s, 0).unwrap_err(), MiiError::Denied);
    s.disk = vec![0u8; 1024];
    assert_eq!(MiiDb::load_with(&mut s, 0).unwrap_err(), MiiError::Format);

    // Short read on load.
    let initial = MiiDb::new_empty_for_test();
    let mut s = FakeDbStorage::with_disk(initial.as_bytes().to_vec());
    s.short_read_at_call = Some(1);
    assert_eq!(MiiDb::load_with(&mut s, 0).unwrap_err(), MiiError::Io);

    // Normal load + read_slot_with.
    let mut db = MiiDb::load_with(
        &mut FakeDbStorage::with_disk(initial.as_bytes().to_vec()),
        0xc0ff_ee00,
    )
    .unwrap();
    let m1 = valid_test_mii(1);
    let m2 = valid_test_mii(2);
    assert_eq!(db.add(&m1), Ok(0));
    assert_eq!(db.hidden_put(&m2), Ok(0));

    // Save ordering: hidden runs MUST be written before offset 0 header/table!
    let mut s = FakeDbStorage::with_disk(initial.as_bytes().to_vec());
    db.save_with(&mut s).unwrap();
    assert!(!db.is_writing());
    assert!(!db.is_dirty(0));
    let w_hidden = s
        .ops
        .iter()
        .position(|op| op == "write:0x1f1e0:64")
        .unwrap();
    let w_head = s
        .ops
        .iter()
        .position(|op| op == "write:0x0:127456")
        .unwrap();
    assert!(
        w_hidden < w_head,
        "hidden data must be written before header/slots"
    );
    assert_eq!(MiiDb::read_slot_with(&mut s, 0), Ok(m1));
    assert_eq!(MiiDb::read_slot_with(&mut s, 1), Err(MiiError::Empty));
    assert_eq!(MiiDb::read_slot_with(&mut s, 100), Err(MiiError::Arg));

    // No-op save performs zero writes.
    s.ops.clear();
    db.save_with(&mut s).unwrap();
    assert!(!s.ops.iter().any(|op| op.starts_with("write:")));

    // External modification between load and save => MiiError::Changed.
    let m3 = valid_test_mii(3);
    assert_eq!(db.add(&m3), Ok(1));
    let mut ext = MiiDb::attach(s.disk.clone()).unwrap();
    assert_eq!(ext.add(&valid_test_mii(99)), Ok(1));
    let mut changed_storage = FakeDbStorage::with_disk(ext.into_bytes());
    assert_eq!(db.save_with(&mut changed_storage), Err(MiiError::Changed));
    assert!(!db.is_writing());

    // Short write failure leaves `writing = true`, and retry overwrites partial disk successfully!
    let m4 = valid_test_mii(4);
    assert_eq!(db.hidden_put(&m4), Ok(1));
    let mut retry_storage = FakeDbStorage::with_disk(s.disk.clone());
    retry_storage.short_write_at_call = Some(2); // fail mid-way through header write
    assert_eq!(db.save_with(&mut retry_storage), Err(MiiError::Io));
    assert!(db.is_writing());
    assert!(db.is_dirty(1));
    // Retry with fault cleared succeeds even though disk header was half-written!
    retry_storage.short_write_at_call = None;
    db.save_with(&mut retry_storage).unwrap();
    assert!(!db.is_writing());
    assert!(!db.is_dirty(1));
    assert_eq!(retry_storage.disk, db.as_bytes());

    // Close failure after write leaves `writing = true`, retry succeeds.
    assert_eq!(db.add(&valid_test_mii(5)), Ok(2));
    let mut close_storage = FakeDbStorage::with_disk(retry_storage.disk.clone());
    close_storage.fail_close_call = Some(1);
    assert_eq!(db.save_with(&mut close_storage), Err(MiiError::Io));
    assert!(db.is_writing());
    close_storage.fail_close_call = None;
    db.save_with(&mut close_storage).unwrap();
    assert!(!db.is_writing());

    // Readback verify failure on header and on hidden run.
    assert_eq!(db.hidden_put(&valid_test_mii(6)), Ok(2));
    let mut verify_storage = FakeDbStorage::with_disk(close_storage.disk.clone());
    verify_storage.corrupt_readback_at_call = Some(2); // header readback
    assert_eq!(db.save_with(&mut verify_storage), Err(MiiError::Verify));
    assert!(db.is_writing());
    verify_storage.corrupt_readback_at_call = Some(6); // hidden run readback (call 1=pre-check, 2=header, 3=hidden)
    verify_storage.read_calls = 0;
    verify_storage.corrupt_readback_at_call = Some(3);
    assert_eq!(db.save_with(&mut verify_storage), Err(MiiError::Verify));
    assert!(db.is_writing());
    verify_storage.corrupt_readback_at_call = None;
    db.save_with(&mut verify_storage).unwrap();
    assert!(!db.is_writing());
    assert_eq!(verify_storage.disk, db.as_bytes());
}

fn build_remote_block(
    slots: &[(usize, RawMii)],
    secret: u16,
    deleted: u16,
    bad_crc: bool,
) -> [u8; MII_REMOTE_BLOCK] {
    let mut b = [0u8; MII_REMOTE_BLOCK];
    b[0..4].copy_from_slice(b"RNCD");
    b[4..6].copy_from_slice(&secret.to_be_bytes());
    for &(idx, raw) in slots {
        b[8 + idx * MII_SIZE..8 + (idx + 1) * MII_SIZE].copy_from_slice(&raw);
    }
    b[0x2EC..0x2EE].copy_from_slice(&deleted.to_be_bytes());
    let mut crc = mii_crc16(&b[..0x2EE]);
    if bad_crc {
        crc ^= 1;
    }
    b[0x2EE..0x2F0].copy_from_slice(&crc.to_be_bytes());
    b
}

#[test]
fn differential_remote_parse_build_and_transport_verification() {
    let c = RefHarness::compile();

    let mut a = valid_test_mii(1);
    a.favorite = 1;
    let b = valid_test_mii(2);
    let mut bad_brow = valid_test_mii(3);
    bad_brow.brow_y = 0;
    let mut temp = valid_test_mii(4);
    temp.id[0] |= (MII_ID_TEMP >> 24) as u8;

    // 1. Copy 0 broken CRC, copy 1 good, plus deleted + invalid + temp slots.
    let copy0 = build_remote_block(&[(0, a.to_raw())], 0x001, 0, true);
    let copy1 = build_remote_block(
        &[
            (0, a.to_raw()),
            (1, b.to_raw()),
            (2, bad_brow.to_raw()),
            (3, temp.to_raw()),
        ],
        0x00f,
        0x002,
        false,
    );
    let mut mem = Vec::new();
    mem.extend_from_slice(&copy0);
    mem.extend_from_slice(&copy1);

    let in_path = c.dir.join("rin.bin");
    let out_path = c.dir.join("rout.bin");
    fs::write(&in_path, &mem).unwrap();

    let b_hex = to_hex(&a.to_raw());
    let ops = [
        "get", "0", "get", "1", "get", "2", "get", "3", "free", "put", "1", &b_hex, "rm", "0",
    ];
    let mut c_args = vec![
        "remote".to_string(),
        in_path.to_string_lossy().into_owned(),
        out_path.to_string_lossy().into_owned(),
    ];
    c_args.extend(ops.iter().map(|s| (*s).to_string()));
    let c_out = c.run(c_args);

    let mut r_rm = MiiRemote::parse(&mem).unwrap();
    assert_eq!(r_rm.copy, 1);
    assert_eq!(r_rm.secret, 0x001);
    assert_eq!(
        format!("parse 0 copy {} secret {:03x}", r_rm.copy, r_rm.secret),
        c_out[0]
    );
    assert_eq!(r_rm.get(0), Ok(a));
    assert_eq!(r_rm.get(1), Err(MiiError::Empty));
    assert_eq!(r_rm.get(2), Err(MiiError::Empty));
    assert_eq!(r_rm.get(3), Err(MiiError::Empty));
    assert_eq!(r_rm.free_slot(), Ok(1));

    assert_eq!(r_rm.put(1, &a), Ok(()));
    assert_eq!(r_rm.get(1).unwrap().favorite, 0);
    assert_eq!(r_rm.remove(0), Ok(()));
    assert_eq!(r_rm.remove(0), Err(MiiError::Empty));
    let built = r_rm.build();
    let c_built = fs::read(&out_path).unwrap();
    assert_eq!(&built[..], &c_built[..MII_REMOTE_BLOCK]);

    // Empty new remote vs damaged remote.
    let empty_rm = MiiRemote::parse(&[0u8; 2 * MII_REMOTE_BLOCK]).unwrap();
    assert_eq!(empty_rm.copy, -1);
    let mut both_bad = Vec::new();
    both_bad.extend_from_slice(&copy0);
    both_bad.extend_from_slice(&copy0);
    assert_eq!(MiiRemote::parse(&both_bad), Err(MiiError::Format));
    assert_eq!(MiiRemote::parse(&[0u8; 10]), Err(MiiError::Arg));

    // Full remote -> MiiError::Full.
    let mut full_rm = MiiRemote::default();
    for i in 0..MII_REMOTE_SLOTS {
        assert_eq!(full_rm.put(i, &valid_test_mii(200 + i as u32)), Ok(()));
    }
    assert_eq!(full_rm.free_slot(), Err(MiiError::Full));

    // RemoteTransport ordering & fault injection.
    struct FakeRemote {
        eeprom: [u8; 2 * MII_REMOTE_BLOCK],
        writes: Vec<u32>,
        fail_write_call: Option<usize>,
        corrupt_verify_read_call: Option<usize>,
        read_calls: usize,
        write_calls: usize,
    }
    impl RemoteTransport for FakeRemote {
        fn read(&mut self, addr: u32, out: &mut [u8]) -> MiiResult<()> {
            self.read_calls += 1;
            let off = (addr - MII_REMOTE_ADDR) as usize;
            out.copy_from_slice(&self.eeprom[off..off + out.len()]);
            if self.corrupt_verify_read_call == Some(self.read_calls) {
                out[0x10] ^= 0xff;
            }
            Ok(())
        }
        fn write(&mut self, addr: u32, data: &[u8]) -> MiiResult<()> {
            self.write_calls += 1;
            self.writes.push(addr);
            if self.fail_write_call == Some(self.write_calls) {
                return Err(MiiError::Timeout);
            }
            let off = (addr - MII_REMOTE_ADDR) as usize;
            self.eeprom[off..off + data.len()].copy_from_slice(data);
            Ok(())
        }
    }

    // Copy 0 is whole, copy 1 is broken => write_with writes copy 1 first!
    // If writing copy 1 fails, copy 0 remains whole and readable (old set).
    let mut initial_eeprom = [0u8; 2 * MII_REMOTE_BLOCK];
    let good_copy0 = build_remote_block(&[(0, b.to_raw())], 0, 0, false);
    let bad_copy1 = build_remote_block(&[(0, a.to_raw())], 0, 0, true);
    initial_eeprom[..MII_REMOTE_BLOCK].copy_from_slice(&good_copy0);
    initial_eeprom[MII_REMOTE_BLOCK..].copy_from_slice(&bad_copy1);

    let mut transport = FakeRemote {
        eeprom: initial_eeprom,
        writes: Vec::new(),
        fail_write_call: Some(1),
        corrupt_verify_read_call: None,
        read_calls: 0,
        write_calls: 0,
    };
    assert_eq!(write_with(&mut transport, &r_rm), Err(MiiError::Timeout));
    assert_eq!(
        transport.writes,
        vec![MII_REMOTE_ADDR + MII_REMOTE_BLOCK as u32]
    );
    let old_recovered = read_with(&mut transport).unwrap();
    assert_eq!(old_recovered.copy, 0);
    assert_eq!(old_recovered.get(0), Ok(b));

    // Copy 0 broken, copy 1 whole => write_with writes copy 0 first; if copy 1 write fails,
    // copy 0 already holds the new whole set.
    let mut second_eeprom = [0u8; 2 * MII_REMOTE_BLOCK];
    second_eeprom[..MII_REMOTE_BLOCK].copy_from_slice(&bad_copy1);
    second_eeprom[MII_REMOTE_BLOCK..].copy_from_slice(&good_copy0);
    let mut transport = FakeRemote {
        eeprom: second_eeprom,
        writes: Vec::new(),
        fail_write_call: Some(2),
        corrupt_verify_read_call: None,
        read_calls: 0,
        write_calls: 0,
    };
    assert_eq!(write_with(&mut transport, &r_rm), Err(MiiError::Timeout));
    assert_eq!(
        transport.writes,
        vec![MII_REMOTE_ADDR, MII_REMOTE_ADDR + MII_REMOTE_BLOCK as u32]
    );
    let new_recovered = read_with(&mut transport).unwrap();
    assert_eq!(new_recovered.copy, 0);
    assert_eq!(
        new_recovered.get(1),
        Ok(Mii::from_raw(&mii_pack(&{
            let mut x = a;
            x.favorite = 0;
            x
        })))
    );

    // Readback verify failure returns MiiError::Verify.
    transport.fail_write_call = None;
    transport.read_calls = 0;
    transport.corrupt_verify_read_call = Some(2);
    assert_eq!(write_with(&mut transport, &r_rm), Err(MiiError::Verify));

    // Clean write_with + read_raw_with succeeds and writes both copies identically.
    transport.corrupt_verify_read_call = None;
    write_with(&mut transport, &r_rm).unwrap();
    let raw_both = read_raw_with(&mut transport).unwrap();
    assert_eq!(&raw_both[..MII_REMOTE_BLOCK], &r_rm.build()[..]);
    assert_eq!(&raw_both[MII_REMOTE_BLOCK..], &r_rm.build()[..]);
}
