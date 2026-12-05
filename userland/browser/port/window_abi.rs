//! Browser window events, copied between the desktop broker and its user process.
pub const NAVIGATE: u32 = 1;
pub const BACK: u32 = 2;
pub const FORWARD: u32 = 3;
pub const RELOAD: u32 = 4;
pub const NEW_TAB: u32 = 5;
pub const CLOSE_TAB: u32 = 6;
pub const NEXT_TAB: u32 = 7;
pub const POINTER_MOVE: u32 = 8;
pub const POINTER_DOWN: u32 = 9;
pub const POINTER_UP: u32 = 10;
pub const SCROLL: u32 = 11;
pub const KEY: u32 = 12;
pub const BOOKMARK: u32 = 13;
pub const BOOKMARKS: u32 = 14;
pub const HISTORY: u32 = 15;
pub const DOWNLOAD: u32 = 16;
