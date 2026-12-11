//! Shared limited-range conversion for packed Wii framebuffers.
pub(crate) fn rgb_to_ycbcr(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(i32::from);
    [
        (16 + ((66 * r + 129 * g + 25 * b + 128) >> 8)).clamp(16, 235) as u8,
        (128 + ((-38 * r - 74 * g + 112 * b + 128) >> 8)).clamp(16, 240) as u8,
        (128 + ((112 * r - 94 * g - 18 * b + 128) >> 8)).clamp(16, 240) as u8,
    ]
}
