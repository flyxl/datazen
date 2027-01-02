
pub const RAIL_WIDTH_COLLAPSED: u32 = 40;
pub const RAIL_WIDTH_EXPANDED: u32 = 112;
pub const NAVIGATOR_WIDTH_DEFAULT: u32 = 280;
pub const NAVIGATOR_WIDTH_MIN: u32 = 200;
pub const NAVIGATOR_WIDTH_MAX: u32 = 500;
pub const SIDEBAR_RAIL_WIDTH_KEY: &str = "sidebar-rail-width";
pub const NAVIGATOR_WIDTH_KEY: &str = "navigator-width";

pub const QUERY_EDITOR_HEIGHT_KEY: &str = "query-editor-height";
pub const QUERY_EDITOR_HEIGHT_DEFAULT: u32 = 320;
pub const QUERY_EDITOR_HEIGHT_MIN: u32 = 100;
pub const QUERY_EDITOR_HEIGHT_MAX: u32 = 900;
pub const QUERY_HISTORY_HEIGHT_KEY: &str = "query-history-height";
pub const QUERY_SIDEBAR_WIDTH_KEY: &str = "query-sidebar-width";
pub const QUERY_SIDEBAR_WIDTH_DEFAULT: u32 = 240;
pub const QUERY_SIDEBAR_WIDTH_MIN: u32 = 160;
pub const QUERY_SIDEBAR_WIDTH_MAX: u32 = 420;

pub const AI_SIDEBAR_WIDTH_KEY: &str = "ai-sidebar-width";
pub const AI_SIDEBAR_WIDTH_DEFAULT: u32 = 320;
pub const AI_SIDEBAR_WIDTH_MIN: u32 = 240;
pub const AI_SIDEBAR_WIDTH_MAX: u32 = 600;

pub const WORKSPACE_SIDEBAR_WIDTH_KEY: &str = "workspace-sidebar-width";
pub const WORKSPACE_SIDEBAR_WIDTH_DEFAULT: u32 = 200;
pub const WORKSPACE_SIDEBAR_WIDTH_MIN: u32 = 150;
pub const WORKSPACE_SIDEBAR_WIDTH_MAX: u32 = 480;

pub const APP_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Inter-Regular.ttf"),
    include_bytes!("../assets/Inter-Medium.ttf"),
    include_bytes!("../assets/Inter-SemiBold.ttf"),
    include_bytes!("../assets/NotoSansSC-Regular.ttf"),
    include_bytes!("../assets/IBMPlexMono-Regular.ttf"),
];
pub(crate) const BUNDLED_FONT_FAMILIES: (&str, &str) = ("Inter, Noto Sans SC", "IBM Plex Mono");

pub const APP_FONT_FAMILIES: (&str, &str) = (
    if cfg!(target_os = "macos") {
        "System Font, Hiragino Sans GB, Inter, Noto Sans SC"
    } else if cfg!(target_os = "windows") {
        "Segoe UI, Microsoft YaHei UI, Microsoft YaHei, Inter, Noto Sans SC"
    } else if cfg!(target_os = "linux") {
        "Cantarell, Ubuntu, Noto Sans, DejaVu Sans, Noto Sans CJK SC, Inter, Noto Sans SC"
    } else {
        BUNDLED_FONT_FAMILIES.0
    },
    BUNDLED_FONT_FAMILIES.1,
);

pub const TABLE_PAGE_SIZE: u32 = 25;
pub const PAGE_SIZE_OPTIONS: [u32; 5] = [25, 50, 100, 200, 500];

pub const TITLEBAR_HEIGHT: f32 = 40.0;
pub const WINDOW_MIN_SIZE: (f32, f32) = (960.0, 640.0);
