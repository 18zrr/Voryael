//! Bounded SMBIOS inventory. A design capacity and a nominal probe rating
//! describe hardware; neither is a live battery charge or temperature.
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub(crate) struct Inventory {
    pub batteries: u16,
    pub design_mwh: Option<u32>,
    pub probes: u16,
    pub nominal_deci_c: Option<i16>,
}

pub(crate) fn parse(mut data: &[u8]) -> Option<Inventory> {
    let mut result = Inventory::default();
    for _ in 0..4096 {
        let length = *data.get(1)? as usize;
        if length < 4 { return None; }
        let field = data.get(..length)?;
        let rest = &data[length..];
        let terminator = rest.windows(2).position(|v| v == [0, 0])?;
        data = &rest[terminator + 2..];
        match field[0] {
            22 if length >= 16 => {
                result.batteries += 1;
                let cap = u16::from_le_bytes([field[10], field[11]]) as u32;
                let mul = field.get(21).copied().unwrap_or(1) as u32;
                if cap != 0 && mul != 0 && result.design_mwh.is_none() {
                    result.design_mwh = Some(cap * mul);
                }
            }
            28 if length >= 20 => {
                result.probes += 1;
                if length >= 22 && result.nominal_deci_c.is_none() {
                    let t = i16::from_le_bytes([field[20], field[21]]);
                    if t != i16::MIN { result.nominal_deci_c = Some(t); }
                }
            }
            127 => return Some(result),
            _ => {}
        }
    }
    None
}
