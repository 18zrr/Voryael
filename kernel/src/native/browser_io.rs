//! Browser events and Explorer snapshots owned by one desktop window.
use super::event;
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::fmt::Write;

const BUSY: &str = "Browser is busy";
const OOM: &str = "Insufficient memory for Browser input";

#[derive(Default)]
pub(super) struct Inbox {
    events: VecDeque<([u32; 4], String)>,
    documents: Vec<Vec<u8>>,
}

/// Keep the last complete status or address if admission fails.
pub(super) fn replace(dst: &mut String, text: &str) -> Result<(), i64> {
    dst.try_reserve_exact(text.len().saturating_sub(dst.len()))
        .map_err(|_| -12i64)?;
    dst.clear();
    dst.push_str(text);
    Ok(())
}

impl Inbox {
    pub(super) fn input(&mut self, header: [u32; 4], text: &str) -> Result<(), &'static str> {
        if text.len() > 2048 {
            return Err(BUSY);
        }
        if header[0] == event::POINTER_MOVE {
            if let Some((old, body)) = self.events.back_mut().filter(|(h, _)| h[0] == header[0]) {
                replace(body, text).map_err(|_| OOM)?;
                *old = header;
                return Ok(());
            }
        }
        if self.events.len() >= 128 {
            return Err(BUSY);
        }
        self.events.try_reserve(1).map_err(|_| OOM)?;
        let mut body = String::new();
        replace(&mut body, text).map_err(|_| OOM)?;
        self.events.push_back((header, body));
        Ok(())
    }

    /// Reserve both entries and the URL before reading the selected file.
    /// On failure no event or document index is consumed.
    pub(super) fn open(
        &mut self,
        read: impl FnOnce() -> Result<Vec<u8>, &'static str>,
    ) -> Result<(), &'static str> {
        if self.documents.len() >= 8 {
            return Err("Close Browser to open more local documents");
        }
        if self.events.len() >= 128 {
            return Err(BUSY);
        }
        self.events.try_reserve(1).map_err(|_| OOM)?;
        self.documents.try_reserve(1).map_err(|_| OOM)?;
        let mut url = String::new();
        url.try_reserve_exact("file:///opened/1.html".len())
            .map_err(|_| OOM)?;
        write!(&mut url, "file:///opened/{}.html", self.documents.len() + 1).map_err(|_| OOM)?;
        let data = read()?;
        self.documents.push(data);
        self.events.push_back(([event::NAVIGATE, 0, 0, 0], url));
        Ok(())
    }

    pub(super) fn document(&self, path: &[u8]) -> Option<&[u8]> {
        let [n @ b'1'..=b'8'] = path.strip_prefix(b"/opened/")?.strip_suffix(b".html")? else {
            return None;
        };
        Some(self.documents.get(usize::from(*n - b'1'))?)
    }

    /// Neither a short request nor a failed user copy delivers a capability.
    pub(super) fn deliver<'a>(
        &mut self,
        capacity: usize,
        output: impl FnOnce(usize) -> Result<&'a mut [u8], i64>,
    ) -> Result<Option<(u32, usize)>, i64> {
        let Some((header, text)) = self.events.front() else {
            return Ok(None);
        };
        let len = 16 + text.len();
        if capacity < len {
            return Err(-28);
        }
        let dst = output(len)?;
        for (bytes, word) in dst[..16].chunks_exact_mut(4).zip(header) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
        dst[16..].copy_from_slice(text.as_bytes());
        let kind = header[0];
        self.events.pop_front();
        Ok(Some((kind, len)))
    }
}
