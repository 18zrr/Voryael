//! Start menu model: open state, search filtering and keyboard selection.
//!
//! The window manager owns the visuals and hit-testing; this module owns the
//! menu's state so keyboard and mouse input share one selection.

use crate::sync::SpinLock;

pub const APPS: &[(&str, u32)] = &[
    ("Terminal", 0x0092_C3FF),
    ("Voryael Monitor", 0x0085_DDD0),
    ("Voryael Settings", 0x00BE_AAFF),
    ("About", 0x00F5_AAD5),
    ("Disks", 0x00FF_BA8C),
    ("Browser", 0x008B_D7ED),
    ("Explorer - File Manager", 0x00ED_CC8B),
    #[cfg(feature="installed-system")]
    ("Code", 0x00AD_DDD8),
    #[cfg(feature="installed-system")]
    ("Photos", 0x00DE_9CAF),
];

pub const APP_COUNT: usize = APPS.len();
const SEARCH_CAPACITY: usize = 16;

struct State {
    session: Option<usize>,
    open: bool,
    selection: usize,
    first_row: usize,
    search: [u8; SEARCH_CAPACITY],
    search_len: usize,
}

static STATE: SpinLock<State> = SpinLock::new(State {
    session: None,
    open: false,
    selection: 0,
    first_row: 0,
    search: [0; SEARCH_CAPACITY],
    search_len: 0,
});

/// Whether the Start menu is currently visible.
pub fn is_open() -> bool {
    STATE.lock().open
}

/// Open the Start menu with a clean search field.
pub fn open() {
    let mut state = STATE.lock();
    state.session = None;
    state.open = true;
    state.selection = 0;
    state.first_row = 0;
    state.search = [0; SEARCH_CAPACITY];
    state.search_len = 0;
}

pub fn close() {
    STATE.lock().open = false;
}

/// Toggle the menu. Returns the new open state.
pub fn toggle() -> bool {
    let mut state = STATE.lock();
    state.open = !state.open;
    if state.open {
        state.session = None;
        state.selection = 0;
        state.first_row = 0;
        state.search = [0; SEARCH_CAPACITY];
        state.search_len = 0;
    }
    state.open
}

fn ranked(state: &State, out: &mut [usize; APP_COUNT]) -> usize {
    let query = &state.search[..state.search_len];
    let mut scores = [0; APP_COUNT];
    let mut count = 0;
    for (index, (name, _)) in APPS.iter().enumerate() {
        if let Some(score) = voryael_ui::search::score(name, query) {
            scores[index] = score;
            out[count] = index;
            count += 1;
        }
    }
    out[..count].sort_unstable_by_key(|&i| (scores[i], i));
    count
}

/// Fill `out` with the applications matching the current search, returning how
/// many entries were written.
pub fn visible(out: &mut [usize; APP_COUNT]) -> usize {
    ranked(&STATE.lock(), out)
}

/// Selection index within the filtered list.
pub fn selection() -> usize {
    STATE.lock().selection
}

pub fn session() -> Option<usize> { STATE.lock().session }
pub fn focus_session(index: Option<usize>) { STATE.lock().session = index; }

/// Copy the current search query and its length.
pub fn search_text() -> ([u8; SEARCH_CAPACITY], usize) {
    let state = STATE.lock();
    (state.search, state.search_len)
}

/// Move the selection by `delta`, clamped to the filtered list.
pub fn move_selection(delta: isize, cols: usize, rows: usize) {
    let mut state = STATE.lock();
    let count = ranked(&state, &mut [0; APP_COUNT]);
    if count == 0 {
        state.selection = 0;
        return;
    }
    let current = state.selection as isize;
    state.selection = (current + delta).clamp(0, count as isize - 1) as usize;
    let row = state.selection / cols;
    state.first_row = state.first_row.clamp((row + 1).saturating_sub(rows), row);
}

/// First visible application row in the Launchpad grid.
pub fn first_row() -> usize { STATE.lock().first_row }

/// Scroll complete tile rows while keeping keyboard activation on-screen.
pub fn scroll(lines: i32, cols: usize, rows: usize, count: usize) -> bool {
    let mut state = STATE.lock();
    let max = count.div_ceil(cols).saturating_sub(rows);
    let row = (state.first_row as i32 - lines).clamp(0, max as i32) as usize;
    if row == state.first_row { return false; }
    state.first_row = row;
    if count != 0 {
        state.selection = state.selection.clamp(row * cols, ((row + rows) * cols).min(count) - 1);
    }
    true
}

/// Select a filtered-list entry by index (used by mouse clicks).
pub fn set_selection(index: usize) {
    let mut state = STATE.lock();
    let count = ranked(&state, &mut [0; APP_COUNT]);
    if count > 0 {
        state.selection = index.min(count - 1);
    }
}

/// Select an application by its entry in [`APPS`] (used by mouse clicks).
pub fn select_app(app: usize) {
    let mut state = STATE.lock();
    let mut list = [0; APP_COUNT];
    let count = ranked(&state, &mut list);
    if let Some(i) = list[..count].iter().position(|&id| id == app) {
        state.selection = i;
    }
}

/// Append a printable character to the search box.
pub fn type_char(byte: u8) -> bool {
    if !(0x20..=0x7E).contains(&byte) {
        return false;
    }
    let mut state = STATE.lock();
    let index = state.search_len;
    if index >= SEARCH_CAPACITY {
        return true;
    }
    state.search[index] = byte;
    state.search_len = index + 1;
    state.selection = 0;
    state.first_row = 0;
    true
}

/// Remove the last search character.
pub fn backspace() -> bool {
    let mut state = STATE.lock();
    if state.search_len > 0 {
        let index = state.search_len - 1;
        state.search[index] = 0;
        state.search_len = index;
        state.selection = 0;
        state.first_row = 0;
        true
    } else {
        false
    }
}

/// The highlighted application index, if the filtered list is not empty.
pub fn selected_app() -> Option<usize> {
    let state = STATE.lock();
    let mut visible = [0usize; APP_COUNT];
    let count = ranked(&state, &mut visible);
    if state.selection < count {
        Some(visible[state.selection])
    } else {
        None
    }
}
