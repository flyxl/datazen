use super::*;

#[test]
fn shared_hit_grid_retains_original_row_major_centres() {
    for r in 0..16 {
        for c in 0..16 {
            let actual = grid_center::<16>(r, c);
            assert_eq!(
                actual.map(f32::to_bits),
                [(c as f32 + 0.5) / 16.0, (r as f32 + 0.5) / 16.0].map(f32::to_bits)
            );
        }
    }
}
