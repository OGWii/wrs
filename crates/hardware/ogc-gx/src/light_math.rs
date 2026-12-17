pub(crate) fn spot_cutoff_radians(cut_off: f32) -> f32 {
    // libogc uses a double M_PI and narrows the expression before cosf.
    (f64::from(cut_off) * core::f64::consts::PI / 180.0) as f32
}
