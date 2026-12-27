//! The native ABI has no symbol resolver. A self-contained ET_DYN image
//! may only use x86-64 RELATIVE relocations to its own writable segments.
use super::{contents, dword, qword, Image, PAGE};
use core::ops::Range;

const PT_DYNAMIC: u32 = 2;
const PT_GNU_RELRO: u32 = 0x6474_e552;
const RELA: u64 = 24;
const PAGE_MASK: u64 = !(PAGE as u64 - 1);
type Result<T> = core::result::Result<T, &'static str>;

impl<'a> Image<'a> {
    /// The load bias must preserve *all* PT_LOAD address/file congruences.
    pub fn load_alignment(&self) -> u64 {
        self.headers.chunks_exact(56).filter(|h| dword(h, 0) == 1 && qword(h, 40) != 0)
            .map(|ph| qword(ph, 48)).fold(PAGE as u64, u64::max)
    }

    fn unique(&self, kind: u32) -> Result<Option<&'a [u8]>> {
        let mut headers = self.headers.chunks_exact(56).filter(|h| dword(h, 0) == kind);
        let first = headers.next();
        if headers.next().is_some() { return Err("duplicate ELF program header"); }
        Ok(first)
    }

    /// Full pages covered by PT_GNU_RELRO, including the leading page.
    /// GNU ld may start the segment in the middle of a mapped page.
    pub fn relro(&self) -> Result<Range<u64>> {
        let Some(h) = self.unique(PT_GNU_RELRO)? else { return Ok(0..0) };
        let start = qword(h, 16);
        let end = start.checked_add(qword(h, 40)).ok_or("RELRO overflow")?;
        let range = (start & PAGE_MASK)..(end & PAGE_MASK);
        if !range.is_empty() && !self.segments().any(|s| {
            let r = s.range();
            s.flags & 3 == 2 && range.start >= r.start && range.end <= r.end
        }) {
            return Err("RELRO outside writable load");
        }
        Ok(range)
    }

    fn rela_table(&self) -> Result<&'a [u8]> {
        let Some(h) = self.unique(PT_DYNAMIC)? else { return Ok(&[]) };
        let bytes = contents(self.file, h).ok_or("invalid dynamic table")?;
        if bytes.len() % 16 != 0 { return Err("truncated dynamic table"); }
        let (mut addr, mut len, mut stride) = (None, None, None);
        let mut terminated = false;
        for entry in bytes.chunks_exact(16) {
            let val = qword(entry, 8);
            match qword(entry, 0) {
                0 => { terminated = true; break; }
                7 if addr.replace(val).is_none() => {}
                8 if len.replace(val).is_none() => {}
                9 if stride.replace(val).is_none() => {}
                // Reject NEEDED, PLT, REL, TEXTREL, RELR and duplicates.
                1 | 2 | 7..=9 | 17..=20 | 22 | 23 | 35..=37 => {
                    return Err("unsupported static PIE dynamic tag");
                }
                30 if val & 4 != 0 => return Err("static PIE text relocation"),
                _ => {}
            }
        }
        if !terminated { return Err("missing dynamic terminator"); }
        if addr.is_none() && len.is_none() && stride.is_none() { return Ok(&[]); }
        let (Some(addr), Some(len), Some(RELA)) = (addr, len, stride) else {
            return Err("incomplete static PIE relocations");
        };
        if len % RELA != 0 || len / RELA > 262144 { return Err("invalid static PIE relocation count"); }
        if len == 0 { return Ok(&[]); }
        self.segments().find_map(|s| {
            let off = addr.checked_sub(s.addr)? as usize;
            s.file.get(off..off.checked_add(len as usize)?)
        }).ok_or("relocations outside file-backed loads")
    }

    /// Validate the complete table against the immutable file before the
    /// loader applies the first store. Never walk relocated user memory.
    pub fn relative_relocations(&self, bias: u64) -> Result<impl Iterator<Item = (u64, u64)> + 'a> {
        if !self.position_independent || self.interpreter.is_some() || self.entry == 0
            || self.headers.len() > 256 * 56 || bias % self.load_alignment() != 0
        {
            return Err("invalid static PIE layout");
        }
        let limit = self.segments().last().ok_or("missing load segment")?.range().end;
        if !matches!(bias.checked_add(limit), Some(n) if n <= 1 << 47) {
            return Err("static PIE bias outside user space");
        }
        let table = self.rela_table()?;
        let tls = self.unique(7)?.map(|ph| {
            let start = qword(ph, 16);
            start..start.saturating_add(qword(ph, 32))
        });
        for r in table.chunks_exact(RELA as usize) {
            let target = qword(r, 0);
            let last = target.checked_add(8).ok_or("relocation overflow")?;
            if qword(r, 8) != 8 || qword(r, 16) > limit
                || !self.segments().any(|s| s.flags & 3 == 2 && target >= s.addr && last <= s.addr + s.size)
                || tls.as_ref().is_some_and(|t| target < t.end && last > t.start)
            {
                return Err("unsupported static PIE relocation");
            }
        }
        Ok(table.chunks_exact(RELA as usize).map(move |r| (bias + qword(r, 0), bias + qword(r, 16))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(bytes: &mut [u8], offset: usize, n: u64) {
        bytes[offset..offset+8].copy_from_slice(&n.to_le_bytes());
    }

    #[test]
    fn static_pie_rejects_bad_tables_symbols_permissions_and_bias() {
        let mut file = [0; 128];
        let mut headers = [0; 3 * 56];
        set(&mut headers, 0, 1 | (6 << 32));
        set(&mut headers, 16, 0x2000);
        set(&mut headers, 32, 128);
        set(&mut headers, 40, 4096);
        set(&mut headers, 48, 0x2000);
        set(&mut headers, 56, 2);
        set(&mut headers, 56 + 32, 64);
        set(&mut headers, 112, PT_GNU_RELRO as u64);
        set(&mut headers, 112 + 16, 0x2000);
        set(&mut headers, 112 + 40, 4096);
        for (i, n) in [7, 0x2040, 8, 24, 9, 24, 0, 0, 0x2100, 8, 0x1000].into_iter().enumerate() {
            set(&mut file, i * 8, n);
        }
        let image = Image { file: &file, headers: &headers, entry: 0x1000,
            interpreter: None, position_independent: true };
        assert_eq!(image.relro().unwrap(), 0x2000..0x3000);
        assert!(image.relative_relocations(0x401000).is_err());
        assert!(image.relative_relocations(u64::MAX - 0x1fff).is_err());
        assert!(image.relative_relocations(0x400000).unwrap().eq([(0x402100, 0x401000)]));
        for (offset, value) in [(0, 1), (8, u64::MAX), (24, 25), (32, 7), (40, 8),
                                (48, 1), (64, 0x2ffc), (64, 0x1000), (72, 0x100000008),
                                (72, 7), (80, u64::MAX)] {
            let mut bad = file;
            set(&mut bad, offset, value);
            let altered = Image { file: &bad, ..image };
            assert!(altered.relative_relocations(0x400000).is_err(), "{offset} {value}");
        }
        let mut bad = headers;
        bad[4] = 5;
        let altered = Image { headers: &bad, ..image };
        assert!(altered.relative_relocations(0x400000).is_err());
        assert!(altered.relro().is_err());
    }
}
