use super::*;
use crate::GridDensity;

#[test]
fn row_height_is_a_default_shifted_by_the_density_delta() {
    assert_eq!(DATA_TABLE_ROW_HEIGHT, 28);
    assert_eq!(density_row_height_delta(GridDensity::Compact), -6);
    assert_eq!(density_row_height_delta(GridDensity::Standard), 0);
    assert_eq!(density_row_height_delta(GridDensity::Relaxed), 8);
    assert_eq!(row_height_for_density(28, GridDensity::Compact), 22);
    assert_eq!(row_height_for_density(32, GridDensity::Standard), 32);
    assert_eq!(row_height_for_density(28, GridDensity::Relaxed), 36);
    assert_eq!(row_height_for_density(2, GridDensity::Compact), -4);
}

#[test]
fn actual_grid_density_and_row_height_keep_the_existing_root_paths() {
    let density: crate::GridDensity = GridDensity::Standard;
    assert_eq!(crate::DATA_TABLE_ROW_HEIGHT, DATA_TABLE_ROW_HEIGHT);
    assert_eq!(crate::density_row_height_delta(density), 0);
    assert_eq!(crate::row_height_for_density(28, density), 28);
}
