//! PVH v1 and Multiboot2 handoff data. The entry stub preserves EBX and
//! maps the first 4 GiB; the bootloader owns the handoff and memory map.
extern "C" {
    static mb2_info_ptr: u64;
    static mb2_valid: u32;
}

/// Only bootloader pointers are permitted here. ACPI-supplied pointers must
/// separately pass the firmware memory policy before being dereferenced.
unsafe fn handoff(base: u64, size: usize) -> Option<&'static [u8]> {
    if base < 4096 || size > 1 << 20 || base.checked_add(size as u64)? > 1 << 32 { return None; }
    Some(core::slice::from_raw_parts(base as *const u8, size))
}

pub(crate) fn tag(id: u32) -> Option<&'static [u8]> {
    // SAFETY: the stub checks EAX before accepting EBX as a Multiboot2
    // pointer. Verify each tag, including padding, inside the total length.
    let data = unsafe {
        if mb2_valid == 0 || !mb2_info_ptr.is_multiple_of(8) { return None; }
        let length = u32::from_le_bytes(handoff(mb2_info_ptr, 4)?.try_into().ok()?) as usize;
        if length < 16 || !length.is_multiple_of(8) { return None; }
        handoff(mb2_info_ptr, length)?
    };
    let mut tags = data.get(8..)?;
    let mut result = None;
    loop {
        let kind = u32::from_le_bytes(tags.get(..4)?.try_into().ok()?);
        let size = u32::from_le_bytes(tags.get(4..8)?.try_into().ok()?) as usize;
        if size < 8 { return None; }
        let tag = tags.get(..size)?;
        tags = tags.get((size + 7) & !7..)?;
        if kind == 0 {
            return if size == 8 && tags.is_empty() { result } else { None };
        }
        if kind == id && result.replace(tag).is_some() { return None; }
    }
}

fn pvh() -> Option<&'static [u8]> {
    // SAFETY: the PVH startup contract supplies EBX with a pointer to a
    // physical start-info structure. The Multiboot2 path uses tags instead.
    let info = unsafe {
        if mb2_valid != 0 { return None; }
        handoff(mb2_info_ptr, 56)?
    };
    (info[..4] == 0x336e_c578u32.to_le_bytes() && info[4..8] == 1u32.to_le_bytes())
        .then_some(info)
}

pub(crate) fn rsdp() -> Option<u64> {
    let base = u64::from_le_bytes(pvh()?[32..40].try_into().ok()?);
    (base != 0).then_some(base)
}

pub(crate) fn memory_map() -> Option<(&'static [u8], usize)> {
    if let Some(map) = tag(6) {
        let stride = u32::from_le_bytes(map.get(8..12)?.try_into().ok()?) as usize;
        if map.get(12..16)? != [0; 4] { return None; }
        return Some((map.get(16..)?, stride));
    }
    let info = pvh()?;
    let base = u64::from_le_bytes(info[40..48].try_into().ok()?);
    let count = u32::from_le_bytes(info[48..52].try_into().ok()?) as usize;
    // SAFETY: PVH v1 supplies an array of 24-byte E820 descriptors. No
    // firmware table address participates in this calculation.
    Some((unsafe { handoff(base, count * 24)? }, 24))
}
