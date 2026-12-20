//! One segment-zero unit. An explicit list must cover every discovered BDF
//! on the root bus. No RMRRs, bridges, or other remappers. The ACPI reader
//! verifies the checksum before handing over the table.
#[derive(Debug, PartialEq)]
pub(crate) struct Description {
    pub base: u64,
    endpoints: [u64; 4],
}
impl Description {
    pub fn covers(&self, bus: u8, slot: u8, function: u8) -> bool {
        let n = 8 * slot as usize + function as usize;
        bus == 0 && n < 256 && self.endpoints[n / 64] & (1 << (n % 64)) != 0
    }
}
pub(crate) fn unit(table: &[u8]) -> Option<Description> {
    let d = table.get(48..)?;
    if d.len() < 16 || d[..2] != [0, 0] || d[4] > 1 || d[6..8] != [0, 0]
        || u16::from_le_bytes([d[2], d[3]]) as usize != d.len() {
        return None;
    }
    let base = u64::from_le_bytes(d[8..16].try_into().ok()?);
    if base == 0 || base & 4095 != 0 || base >= 1 << 52 { return None; }
    let mut scopes = &d[16..];
    let mut endpoints = if d[4] == 1 { [u64::MAX; 4] } else { [0; 4] };
    while !scopes.is_empty() {
        let len = *scopes.get(1)? as usize;
        if len != 8 || scopes.len() < len { return None; }
        match scopes[0] {
            1 if d[4] == 0 && scopes[5] == 0 && scopes[6] < 32 && scopes[7] < 8 => {
                let i = (8 * scopes[6] + scopes[7]) as usize;
                endpoints[i / 64] |= 1 << (i % 64);
            }
            3 | 4 => {}
            _ => return None,
        }
        scopes = scopes.get(len..)?;
    }
    (endpoints != [0; 4]).then_some(Description { base, endpoints })
}
