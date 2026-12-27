//! Read regular files from an immutable ustar boot module without unpacking it.

pub(super) struct Member<'a> {
    pub bytes: &'a [u8],
    pub offset: usize,
}

/// Look up a slash-prefixed short ustar name. Never follow links or interpret
/// archive members as commands or host paths.
pub(super) fn find<'a>(tar: &'a [u8], path: &str) -> Option<Member<'a>> {
    named(tar, path.strip_prefix('/')?)
}

/// Look up a bundled tool whose name was already checked by the launcher.
pub(super) fn named<'a>(tar: &'a [u8], name: &str) -> Option<Member<'a>> {
    let path = name.as_bytes();
    let mut offset = 0usize;
    loop {
        let start = offset.checked_add(512)?;
        let header = tar.get(offset..start)?;
        if header[0] == 0 { return None; }
        let size = core::str::from_utf8(&header[124..136]).ok()?.trim_end_matches(['\0', ' ']).trim();
        let end = start.checked_add(usize::from_str_radix(size, 8).ok()?)?;
        let name = header[..100].split(|b| *b == 0).next()?;
        if header[345] == 0 && name == path && matches!(header[156], 0 | b'0') {
            return Some(Member { bytes: tar.get(start..end)?, offset: start });
        }
        offset = end.checked_next_multiple_of(512)?;
    }
}
