
use rune::El;

use crate::{ui::kit::kit, views::settings::manual_update_section::ManualUpdateSection, AppState};

const RELEASES_URL: &str = "https://github.com/flyxl/datazen/releases";
const NATIVE_VARIANT: &str = "custom";

pub(super) fn view(dark: bool, layer: &mut Vec<El>) -> El {
    ManualUpdateSection::<AppState>::new(NATIVE_VARIANT)
        .on_open_releases(|_, tx| {
            let _ = tx.open_url(RELEASES_URL);
        })
        .build(kit(dark), layer)
}
