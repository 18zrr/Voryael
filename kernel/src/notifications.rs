//! Bounded in-memory notification history for the current desktop session.
use crate::{sync::SpinLock, timer};
/// Banner preference bits use this stable order.
pub(crate) const SOURCES: [&str; 7] = [
    "Explorer",
    "Editor",
    "Browser",
    "Screenshot",
    "Settings",
    "Storage",
    "Application",
];

#[derive(Clone, Copy)]
pub(crate) struct Notice {
    pub id: u64,
    pub source: &'static str,
    pub second: u64,
    pub created: u64,
    bytes: [u8; 96],
    len: usize,
}

impl Notice {
    const EMPTY: Self = Self {
        id: 0,
        source: "",
        second: 0,
        created: 0,
        bytes: [0; 96],
        len: 0,
    };
    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

static HISTORY: SpinLock<[Notice; 8]> = SpinLock::new([Notice::EMPTY; 8]);

pub(crate) fn post(source: &'static str, text: &str) {
    let mut notice = Notice {
        source,
        second: timer::ticks() / 100,
        created: timer::ticks(),
        ..Notice::EMPTY
    };
    let mut len = text.len().min(notice.bytes.len());
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    notice.bytes[..len].copy_from_slice(&text.as_bytes()[..len]);
    notice.len = len;
    let mut history = HISTORY.lock();
    // Two actions can complete on the same 10 ms timer tick. Allocate IDs
    // under the history lock so grouping and dismissal preserve post order.
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    notice.id = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    history.rotate_right(1);
    history[0] = notice;
    crate::wm::invalidate();
}

pub(crate) fn snapshot() -> [Notice; 8] {
    *HISTORY.lock()
}

pub(crate) fn latest() -> Notice {
    HISTORY.lock()[0]
}

/// Group by most recently active source, retaining newest-first order within it.
pub(crate) fn grouped() -> [Notice; 8] {
    let history = snapshot();
    let mut result = history;
    result.sort_unstable_by_key(|item| {
        let group = history
            .iter()
            .position(|v| v.source == item.source)
            .unwrap_or(8);
        (group, core::cmp::Reverse(item.id))
    });
    result
}

pub(crate) fn count() -> usize {
    HISTORY
        .lock()
        .iter()
        .take_while(|n| !n.source.is_empty())
        .count()
}

pub(crate) fn dismiss(id: u64) {
    let mut history = HISTORY.lock();
    if let Some(i) = history.iter().position(|n| n.id == id) {
        history[i..].rotate_left(1);
        history[7] = Notice::EMPTY;
    }
}

pub(crate) fn clear() {
    HISTORY.lock().fill(Notice::EMPTY);
}
