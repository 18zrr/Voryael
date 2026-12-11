//! Read the public Intel TLV container format, not the MCU instruction stream.

/// Check the host-side envelope of an AX200 API 77 image before transport setup.
/// This does not authenticate firmware or imply that the device accepted it.
pub(super) fn check_ax200(image: &[u8]) -> Result<(), &'static str> {
    check_runtime(image, 77)
}

fn check_runtime(image: &[u8], api: u32) -> Result<(), &'static str> {
    if image.len() > 4 << 20 || image.get(..8) != Some(b"\0\0\0\0IWL\n") {
        return Err("Invalid Intel TLV header");
    }
    let mut records = image.get(88..).ok_or("Truncated Intel TLV header")?;
    let mut version = None;
    let mut has_runtime = false;
    while !records.is_empty() {
        let header = records.get(..8).ok_or("Truncated TLV header")?;
        let kind = u32::from_le_bytes(header[..4].try_into().unwrap());
        let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        let data = records[8..].get(..size).ok_or("Truncated TLV payload")?;
        // `size` now fits within the bounded image.
        records = records
            .get(8 + ((size + 3) & !3)..)
            .ok_or("Truncated TLV padding")?;
        match kind {
            19 => {
                if size <= 4 {
                    return Err("Empty runtime section");
                }
                let offset = u32::from_le_bytes(data[..4].try_into().unwrap());
                if !matches!(offset, 0xffffcccc | 0xaaaabbbb) {
                    has_runtime = true;
                }
            }
            36 => {
                if version.is_some() || size != 12 {
                    return Err("Invalid firmware version record");
                }
                version = Some(u32::from_le_bytes(data[..4].try_into().unwrap()));
            }
            _ => {}
        }
    }
    if version != Some(api) {
        return Err("Unexpected firmware API");
    }
    if !has_runtime {
        return Err("Missing runtime sections");
    }
    Ok(())
}

/// Check the SO/GF runtime and the separate platform NVM container.
/// Board selection and upload still require the SKU returned by firmware.
pub(super) fn check_ax211(image: &[u8], mut pnvm: &[u8]) -> Result<(), &'static str> {
    check_runtime(image, 89)?;
    if pnvm.len() > 1 << 20 {
        return Err("Invalid PNVM size");
    }
    let mut sections = 0;
    let mut has_data = false;
    while !pnvm.is_empty() {
        let header = pnvm.get(..8).ok_or("Truncated PNVM header")?;
        let kind = u32::from_le_bytes(header[..4].try_into().unwrap());
        let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        pnvm = pnvm
            .get(8..)
            .and_then(|b| b.get(size.checked_add(3)? & !3..))
            .ok_or("Truncated PNVM data")?;
        match kind {
            64 if size == 12 && (sections == 0 || has_data) => {
                sections += 1;
                has_data = false;
            }
            19 if sections > 0 && size > 4 => has_data = true,
            64 | 19 => return Err("Invalid PNVM section"),
            _ => {}
        }
    }
    if !has_data {
        return Err("Missing PNVM section");
    }
    Ok(())
}
