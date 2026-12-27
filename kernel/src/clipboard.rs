//! Session-local text clipboard shared by the editor and shell.
use crate::sync::SpinLock;
use arrayvec::ArrayString;
use zeroize::Zeroize;

pub(crate) const LIMIT: usize = 4096;
static TEXT: SpinLock<ArrayString<LIMIT>> = SpinLock::new(ArrayString::new_const());

/// Producers use the editor's ASCII/LF repertoire. Cursor offsets in
/// the shell and editor are byte offsets, including after a paste.
pub(crate) fn set(text: &str) {
    if text.len() > LIMIT || !text.bytes().all(|b| matches!(b, b'\n' | 32..=126)) {
        return;
    }
    let mut current = TEXT.lock();
    current.zeroize();
    current.push_str(text);
}

/// Copy into an already reserved destination. Do not call UI or I/O
/// callbacks while borrowing the clipboard.
pub(crate) fn read<R>(copy: impl FnOnce(&str) -> R) -> R {
    copy(&TEXT.lock())
}
