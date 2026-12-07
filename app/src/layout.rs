//! Window + grid layout constants (original Main.qml / WallpaperCard.qml).

pub const DEFAULT_WINDOW_W: f32 = 1200.0; // Main.qml width=1200
pub const DEFAULT_WINDOW_H: f32 = 850.0; // Main.qml height=850

pub const CARD_MARGIN: f32 = 6.0; // WallpaperCard anchors.margins=6
pub const CARD_RADIUS: f32 = 12.0; // WallpaperCard radius=12
pub const CARD_ASPECT: f32 = 0.7; // cellHeight = cellWidth * 0.7

pub const MIN_COLUMNS: usize = 2; // Main.qml max(2, columns); MIN_COLUMNS=2
pub const DEFAULT_COLUMNS: usize = 4; // DEFAULT_SETTINGS columns='4'
pub const MIN_SETTING_COLUMNS: i64 = 2; // SettingsDialog from=2
pub const MAX_SETTING_COLUMNS: i64 = 10; // SettingsDialog to=10

pub const INFO_MESSAGE_SECS: f32 = 5.0; // Main.qml infoTimer interval=5000

/// Craft Anything requirement (not in original): draw ~120 frames, then save PNG.
pub const SCREENSHOT_FRAMES: u32 = 120;
