pub(crate) fn spot_cutoff_radians(cut_off: f32) -> f32 {
    // libogc uses a double M_PI and narrows the expression before cosf.
    (f64::from(cut_off) * core::f64::consts::PI / 180.0) as f32
}

pub(crate) fn distance_attenuation_disabled(ref_dist: f32, ref_brite: f32) -> bool {
    // The C ordered comparisons allow NaN to reach the coefficient calculation.
    ref_dist < 0.0 || (!ref_brite.is_nan() && !(0.0..1.0).contains(&ref_brite))
}

pub(crate) fn spot_disabled(cut_off: f32) -> bool {
    // C's ordered comparisons do not disable a NaN cutoff.
    !cut_off.is_nan() && !(0.0..=90.0).contains(&cut_off)
}

#[cfg(test)]
mod tests {
    use super::{distance_attenuation_disabled, spot_disabled};

    #[test]
    fn light_spot_uses_inclusive_bounds_and_preserves_nan() {
        assert!(spot_disabled(-0.1));
        assert!(spot_disabled(90.1));
        assert!(spot_disabled(f32::INFINITY));
        assert!(spot_disabled(f32::NEG_INFINITY));
        assert!(!spot_disabled(-0.0));
        assert!(!spot_disabled(90.0));
        assert!(!spot_disabled(f32::NAN));
    }

    #[test]
    fn forced_off_preserves_c_ordered_float_comparisons() {
        for (distance, brightness, disabled) in [
            (-1.0, 0.5, true),
            (-1.0, f32::NAN, true),
            (10.0, -0.1, true),
            (10.0, -0.0, false),
            (10.0, 0.5, false),
            (10.0, 1.0, true),
            (10.0, f32::INFINITY, true),
            (10.0, f32::NEG_INFINITY, true),
            (10.0, f32::NAN, false),
            (f32::NAN, 0.5, false),
        ] {
            assert_eq!(
                distance_attenuation_disabled(distance, brightness),
                disabled
            );
        }
    }
}
