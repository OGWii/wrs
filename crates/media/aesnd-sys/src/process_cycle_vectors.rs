//! Test vectors from libogc 635e9e02878dbdc11a5077089e973df33a93fea5.
//!
//! Execute PPCTicksToUs from gc/tuxedo/ppc/clock.h for each timebase.
//! Record the u32 return and binary32 usage from libaesnd/aesndlib.c.

pub(super) struct MetricVector {
    pub ticks: u64,
    pub time: u32,
    pub usage_bits: u32,
}

const fn metric(ticks: u64, wii: (u32, u32), gamecube: (u32, u32)) -> MetricVector {
    let (time, usage_bits) = if cfg!(gamecube) { gamecube } else { wii };
    MetricVector {
        ticks,
        time,
        usage_bits,
    }
}

pub(super) const METRICS: &[MetricVector] = &[
    // Conversion thresholds and ordinary completed DSP intervals.
    metric(0, (0, 0x0000_0000), (0, 0x0000_0000)),
    metric(40, (0, 0x0000_0000), (0, 0x0000_0000)),
    metric(41, (0, 0x0000_0000), (1, 0x3d4c_cccd)),
    metric(60, (0, 0x0000_0000), (1, 0x3d4c_cccd)),
    metric(61, (1, 0x3d4c_cccd), (1, 0x3d4c_cccd)),
    metric(60_750, (1_000, 0x4248_0000), (1_500, 0x4296_0000)),
    metric(81_000, (1_333, 0x4285_4ccd), (2_000, 0x42c8_0000)),
    metric(121_500, (2_000, 0x42c8_0000), (3_000, 0x4316_0000)),
    // First microsecond not exactly representable as f32 on each target.
    metric(
        679_477_289,
        (11_184_811, 0x4908_8889),
        (16_777_217, 0x494c_ccce),
    ),
    metric(
        1_019_215_933,
        (16_777_217, 0x494c_ccce),
        (25_165_825, 0x4999_999a),
    ),
    // First microsecond beyond u32 on each target.
    metric(
        173_946_175_488,
        (2_863_311_530, 0x4d08_8888),
        (0, 0x4d4c_cccd),
    ),
    metric(
        260_919_263_232,
        (0, 0x4d4c_cccd),
        (2_147_483_648, 0x4d99_999a),
    ),
    // Wrapping scaled ticks and, on GameCube, the usage numerator.
    metric(
        4_611_686_018_427_387_904,
        (0, 0x0000_0000),
        (3_446_578_694, 0x59a1_d139),
    ),
    metric(
        9_223_372_036_854_775_808,
        (0, 0x0000_0000),
        (0, 0x0000_0000),
    ),
    metric(
        18_446_744_073_709_551_615,
        (2_297_719_129, 0x5957_c1a2),
        (2_598_190_092, 0x58f5_f657),
    ),
];
