//! Layout, font, and window constants for the DataZen Rune UI.

pub const RAIL_WIDTH_COLLAPSED: u32 = 40;
pub const RAIL_WIDTH_EXPANDED: u32 = 112;
pub const NAVIGATOR_WIDTH_DEFAULT: u32 = 280;
pub const NAVIGATOR_WIDTH_MIN: u32 = 200;
pub const NAVIGATOR_WIDTH_MAX: u32 = 500;
pub const SIDEBAR_RAIL_WIDTH_KEY: &str = "sidebar-rail-width";
pub const NAVIGATOR_WIDTH_KEY: &str = "navigator-width";

/// Query panel layout (A3): editor height and the in-query sidebar width,
/// persisted through `Setting::Layout` like every other split.
pub const QUERY_EDITOR_HEIGHT_KEY: &str = "query-editor-height";
pub const QUERY_EDITOR_HEIGHT_DEFAULT: u32 = 320;
/// Match the React query editor's minimum while leaving room for its results.
pub const QUERY_EDITOR_HEIGHT_MIN: u32 = 100;
pub const QUERY_EDITOR_HEIGHT_MAX: u32 = 900;
pub const QUERY_HISTORY_HEIGHT_KEY: &str = "query-history-height";
pub const QUERY_SIDEBAR_WIDTH_KEY: &str = "query-sidebar-width";
pub const QUERY_SIDEBAR_WIDTH_DEFAULT: u32 = 240;
pub const QUERY_SIDEBAR_WIDTH_MIN: u32 = 160;
pub const QUERY_SIDEBAR_WIDTH_MAX: u32 = 420;

/// The AI assistant aside (T009-S7): React's `useResizable` in
/// `ContentViewDrawers.tsx` (`initialSize: 320, minSize: 240, maxSize:
/// 600`, stored as `connection.aiSidebar`). Rune persists it through
/// `Setting::Layout` like every other split; the key differs because
/// the layout settings store is Rune's own, not React's storage key.
pub const AI_SIDEBAR_WIDTH_KEY: &str = "ai-sidebar-width";
pub const AI_SIDEBAR_WIDTH_DEFAULT: u32 = 320;
pub const AI_SIDEBAR_WIDTH_MIN: u32 = 240;
pub const AI_SIDEBAR_WIDTH_MAX: u32 = 600;

/// The workspace mode's navigator rail (T200): React's `useResizable` in
/// `WorkspaceView.tsx` (`initialSize: 200, minSize: 150, maxSize: 480`,
/// stored as `resize:workspace-sidebar-width`). Rune persists it through
/// `Setting::Layout` like every other split; the key drops React's
/// `resize:` prefix (the layout store's own namespace, the AI-sidebar
/// precedent).
pub const WORKSPACE_SIDEBAR_WIDTH_KEY: &str = "workspace-sidebar-width";
pub const WORKSPACE_SIDEBAR_WIDTH_DEFAULT: u32 = 200;
pub const WORKSPACE_SIDEBAR_WIDTH_MIN: u32 = 150;
pub const WORKSPACE_SIDEBAR_WIDTH_MAX: u32 = 480;

/// The web and exported diagrams use only bundled families. Native windows
/// keep the same pool for machines with missing or disabled system fonts.
pub const APP_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Inter-Regular.ttf"),
    include_bytes!("../assets/Inter-Medium.ttf"),
    include_bytes!("../assets/Inter-SemiBold.ttf"),
    include_bytes!("../assets/NotoSansSC-Regular.ttf"),
    include_bytes!("../assets/IBMPlexMono-Regular.ttf"),
];
pub(crate) const BUNDLED_FONT_FAMILIES: (&str, &str) = ("Inter, Noto Sans SC", "IBM Plex Mono");

// Rune resolves named families through CoreText, DirectWrite or Fontconfig.
// Keep Mono bundled: the editor selects SystemMono separately by preference.
pub const APP_FONT_FAMILIES: (&str, &str) = (
    if cfg!(target_os = "macos") {
        // Rune's outline renderer uses Hiragino for Simplified Chinese.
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
/// Values shared by the default setting and per-tab table reads.
pub const PAGE_SIZE_OPTIONS: [u32; 5] = [25, 50, 100, 200, 500];

/// The app's window chrome (L3): self-drawn 40pt titlebar and a minimum size
/// aligned with the React Web app's main workspace.
pub const TITLEBAR_HEIGHT: f32 = 40.0;
pub const WINDOW_MIN_SIZE: (f32, f32) = (960.0, 640.0);
