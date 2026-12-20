//! Limine native protocol request responses.

use core::ptr::read_unaligned;

use crate::diagnostics;

extern "C" {
    static limine_module_request: [u64; 6];
    static limine_framebuffer_request: [u64; 6];
    static limine_rsdp_request: [u64; 6];
    static limine_smbios_request: [u64; 6];
    static limine_memmap_request: [u64; 6];
    static limine_hhdm_request: [u64; 6];
    static limine_kernel_address_request: [u64; 6];
    static limine_executable_cmdline_request: [u64; 6];
    static limine_cs: u16;
}

/// Data of a boot module (trusted Limine response, resident until explicitly reclaimed).
pub fn module_bytes(index: usize) -> Option<&'static [u8]> {
    #[repr(C)]
    struct ModuleList {
        revision: u64,
        count: u64,
        files: *const *const Module,
    }
    // Only the common prefix of limine_file is needed.
    #[repr(C)]
    struct Module {
        revision: u64,
        address: *const u8,
        size: u64,
    }
    let modules: &ModuleList = unsafe { response(&limine_module_request) }?;
    if index as u64 >= modules.count || modules.files.is_null() { return None; }
    let file = unsafe { (*modules.files.add(index)).as_ref() }?;
    if file.address.is_null() || file.size > isize::MAX as u64 { return None; }
    Some(unsafe { core::slice::from_raw_parts(file.address, file.size as usize) })
}

#[repr(C)]
pub struct LimineFramebuffer {
    pub address: u64,
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    pub memory_model: u8,
    pub red_mask_size: u8,
    pub red_mask_shift: u8,
    pub green_mask_size: u8,
    pub green_mask_shift: u8,
    pub blue_mask_size: u8,
    pub blue_mask_shift: u8,
    pub unused: [u8; 7],
    pub edid_size: u64,
    pub edid: u64,
    pub mode_count: u64,
    pub modes: u64,
    pub upright_rotation: u64,
}

#[repr(C)]
pub struct LimineFramebufferResponse {
    pub revision: u64,
    pub framebuffer_count: u64,
    pub framebuffers: u64,
}

#[repr(C)]
pub struct LimineRsdpResponse {
    pub revision: u64,
    pub address: u64,
}

#[repr(C)]
pub struct LimineHhdmResponse {
    pub revision: u64,
    pub offset: u64,
}

#[repr(C)]
pub struct LimineKernelAddressResponse {
    pub revision: u64,
    pub physical_base: u64,
    pub virtual_base: u64,
}

#[repr(C)]
pub struct LimineCmdlineResponse {
    pub revision: u64,
    pub cmdline: u64,
}

#[repr(C)]
pub struct LimineMemmapEntry {
    pub base: u64,
    pub length: u64,
    pub entry_type: u64,
}

#[repr(C)]
pub struct LimineMemmapResponse {
    pub revision: u64,
    pub entry_count: u64,
    pub entries: u64,
}

unsafe fn response<T>(request: &[u64; 6]) -> Option<&'static T> {
    let pointer = request[5];
    if pointer == 0 {
        None
    } else {
        Some(&*(pointer as *const T))
    }
}

/// Returns the first framebuffer reported by Limine.
pub fn framebuffer() -> Option<&'static LimineFramebuffer> {
    let response: &LimineFramebufferResponse = unsafe { response(&limine_framebuffer_request) }?;
    if response.framebuffer_count == 0 || response.framebuffers == 0 {
        return None;
    }
    let first = unsafe { read_unaligned(response.framebuffers as *const u64) };
    if first == 0 {
        return None;
    }
    Some(unsafe { &*(first as *const LimineFramebuffer) })
}

/// Returns the RSDP address reported by Limine.
pub fn rsdp_address() -> u64 {
    unsafe { response::<LimineRsdpResponse>(&limine_rsdp_request) }
        .map(|response| response.address)
        .unwrap_or(0)
}

/// Revision-zero Limine supplies virtual entry point addresses. Structure
/// table addresses inside the entry point itself remain physical.
pub(crate) fn smbios() -> Option<&'static [u8]> {
    let fields: &[u64; 3] = unsafe { response(&limine_smbios_request) }?;
    for &(ptr, size) in &[(fields[2], 24), (fields[1], 31)] {
        if ptr < hhdm_offset() || ptr == 0 { continue; }
        // SAFETY: Limine owns these fixed-format firmware responses.
        let ep = unsafe { core::slice::from_raw_parts(ptr as *const u8, size) };
        let checksum = |v:&[u8]| v.iter().fold(0u8, |a,b| a.wrapping_add(*b)) == 0;
        if !checksum(ep) { continue; }
        let (base, len) = if size == 24 && ep.starts_with(b"_SM3_") && ep[6] == 24 {
            (u64::from_le_bytes(ep[16..24].try_into().ok()?),
             u32::from_le_bytes(ep[12..16].try_into().ok()?) as u64)
        } else if size == 31 && ep.starts_with(b"_SM_") && ep[5] == 31
            && &ep[16..21] == b"_DMI_" && checksum(&ep[16..]) {
            (u32::from_le_bytes(ep[24..28].try_into().ok()?) as u64,
             u16::from_le_bytes(ep[22..24].try_into().ok()?) as u64)
        } else { continue };
        if base < 4096 || len > 1024 * 1024 || base.checked_add(len)? > 1 << 32 { continue; }
        // Read during boot only. SMBIOS 3 describes a maximum, so stop
        // parsing at type 127, never at the end of an arbitrary string.
        return Some(unsafe { core::slice::from_raw_parts((hhdm_offset() + base) as *const u8, len as usize) });
    }
    None
}

/// Return `(entry_count, usable_bytes)` from the Limine memory map.
/// Limine type 0 is conventional usable RAM.
pub fn memory_summary() -> (u64, u64) {
    let response: &LimineMemmapResponse = match unsafe { response(&limine_memmap_request) } {
        Some(response) => response,
        None => return (0, 0),
    };
    let table = response.entries as *const u64;
    let mut usable = 0u64;
    for index in 0..response.entry_count {
        let pointer = unsafe { read_unaligned(table.add(index as usize)) };
        let entry = unsafe { &*(pointer as *const LimineMemmapEntry) };
        if entry.entry_type == 0 {
            usable = usable.saturating_add(entry.length);
        }
    }
    (response.entry_count, usable)
}

/// Visit usable whole frames, excluding bootstrap memory and all firmware,
/// bootloader, kernel, framebuffer and module entries. Reject an unordered
/// or overlapping usable map before handing any part to the allocator.
pub(crate) fn usable_pages(mut visit: impl FnMut(usize, usize)) {
    let Some(response): Option<&LimineMemmapResponse> = (unsafe { response(&limine_memmap_request) })
        else { return };
    let table = response.entries as *const u64;
    if table.is_null() || response.entry_count > 65536 { return; }
    let entries = (0..response.entry_count).filter_map(|index| {
        let pointer = unsafe { read_unaligned(table.add(index as usize)) };
        let entry = unsafe { (pointer as *const LimineMemmapEntry).as_ref()? };
        if entry.entry_type != 0 { return None; }
        let start = entry.base.max(4 << 20).div_ceil(4096);
        let end = entry.base.checked_add(entry.length)? / 4096;
        (end > start && end <= 1 << 35).then_some((start as usize, end as usize))
    });
    let mut last = 0;
    for (a, b) in entries.clone() {
        if a < last { return; }
        last = b;
    }
    for (a, b) in entries { visit(a, b); }
}

/// Report the memory map over the serial console.
pub fn report_memory_map() {
    let response: &LimineMemmapResponse = match unsafe { response(&limine_memmap_request) } {
        Some(response) => response,
        None => return,
    };

    diagnostics::puts("[limine] memory map entries: ");
    diagnostics::put_hex(response.entry_count);
    diagnostics::puts("\n");

    let table = response.entries as *const u64;
    for index in 0..response.entry_count.min(16) {
        let pointer = unsafe { read_unaligned(table.add(index as usize)) };
        let entry = unsafe { &*(pointer as *const LimineMemmapEntry) };
        diagnostics::puts("  ");
        diagnostics::put_hex(entry.base);
        diagnostics::puts(" +");
        diagnostics::put_hex(entry.length);
        diagnostics::puts(" type=");
        diagnostics::put_hex(entry.entry_type);
        diagnostics::puts("\n");
    }
}

/// Code selector Limine entered with (used for our IDT gates).
pub fn code_selector() -> u16 {
    unsafe { limine_cs }
}

/// The command line Limine passed for the loaded executable.
pub fn cmdline() -> &'static str {
    let Some(response) = (unsafe {
        response::<LimineCmdlineResponse>(&limine_executable_cmdline_request)
    }) else {
        return "";
    };
    if response.cmdline == 0 {
        return "";
    }
    let pointer = response.cmdline as *const u8;
    let mut length = 0usize;
    while length < 512 {
        if unsafe { read_unaligned(pointer.add(length)) } == 0 {
            break;
        }
        length += 1;
    }
    let bytes = unsafe { core::slice::from_raw_parts(pointer, length) };
    core::str::from_utf8(bytes).unwrap_or("")
}

/// How the kernel should present itself, selected by the Limine entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BootMode {
    /// Full graphical desktop.
    Normal,
    /// Graphical desktop at a conservative resolution with reduced effects.
    Safe,
    /// Text recovery console rendered into the framebuffer.
    Recovery,
}

/// Parse the boot mode from the executable command line.
///
/// Recognised tokens are `safe`, `recovery`, and `text`; the recovery console
/// wins over safe graphics so a broken display path always has an escape.
pub fn boot_mode() -> BootMode {
    let mut mode = BootMode::Normal;
    for token in cmdline().split_ascii_whitespace() {
        if token.eq_ignore_ascii_case("recovery") || token.eq_ignore_ascii_case("text") {
            return BootMode::Recovery;
        }
        if token.eq_ignore_ascii_case("safe") {
            mode = BootMode::Safe;
        }
    }
    mode
}

/// Human-readable boot mode for logs and the About window.
pub fn mode_name(mode: BootMode) -> &'static str {
    match mode {
        BootMode::Normal => "normal",
        BootMode::Safe => "safe graphics",
        BootMode::Recovery => "recovery console",
    }
}

/// Higher-half direct map offset reported by Limine.
pub fn hhdm_offset() -> u64 {
    unsafe { response::<LimineHhdmResponse>(&limine_hhdm_request) }
        .map(|response| response.offset)
        .unwrap_or(0)
}

/// Physical and virtual base addresses of the loaded kernel image.
pub fn kernel_address() -> Option<(u64, u64)> {
    let response: &LimineKernelAddressResponse =
        unsafe { response(&limine_kernel_address_request) }?;
    if response.physical_base == 0 || response.virtual_base == 0 {
        return None;
    }
    Some((response.physical_base, response.virtual_base))
}

/// Convert a kernel virtual address to its physical address under Limine.
///
/// Limine may load the kernel at an arbitrary physical base (it is not
/// guaranteed to honour the ELF physical address), so use the kernel address
/// response instead of assuming 0x100000. Buffers in the HHDM are converted
/// through the HHDM offset.
pub fn physical(address: usize) -> u64 {
    if !is_active() {
        return address as u64;
    }
    if let Some((physical_base, virtual_base)) = kernel_address() {
        if address as u64 >= virtual_base {
            return physical_base + (address as u64 - virtual_base);
        }
    }
    let offset = hhdm_offset() as usize;
    if offset != 0 && address >= offset {
        (address - offset) as u64
    } else {
        address as u64
    }
}

/// True when booted through the native Limine protocol.
pub fn is_active() -> bool {
    unsafe { limine_framebuffer_request[5] != 0 || limine_rsdp_request[5] != 0 }
}
