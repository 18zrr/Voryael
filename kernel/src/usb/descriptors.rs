//! Validate the complete configuration before either host enables an
//! interface. An endpoint in an alternate setting is not active by default.
/// xHCI speed IDs: full, low, high, SuperSpeed. Only SuperSpeed encodes
/// the control packet size as an exponent.
pub(crate) fn ep0(speed: u32, packet: u8) -> bool {
    match speed {
        1 => matches!(packet, 8 | 16 | 32 | 64),
        2 => packet == 8,
        3 => packet == 64,
        4 => packet == 9,
        _ => false,
    }
}

pub(crate) fn bulk_packet(speed: u32, packet: u16) -> bool {
    match speed {
        1 => matches!(packet, 8 | 16 | 32 | 64),
        3 => packet == 512,
        4 => packet == 1024,
        _ => false,
    }
}

pub(crate) fn interrupt_packet(speed: u32, packet: u16, interval: u8) -> bool {
    if interval == 0 || packet == 0 {
        return false;
    }
    match speed {
        1 => packet <= 64,
        2 => packet <= 8,
        3 | 4 => packet <= 1024 && interval <= 16,
        _ => false,
    }
}

/// USB 2.0 hub header followed by DeviceRemovable and PortPwrCtrlMask.
/// Some hubs omit the reserved bit in the second (obsolete) bitmap.
pub(crate) fn hub(length: u8, ports: u8, packet: u16) -> bool {
    let bitmap = (1 + u16::from(ports)).div_ceil(8);
    (1..=15).contains(&ports)
        && (bitmap..=16).contains(&packet)
        && (7 + bitmap + u16::from(ports).div_ceil(8)..=7 + 2 * bitmap).contains(&u16::from(length))
}

#[test]
fn hub_port_count_determines_both_bitmap_lengths() {
    for ports in 1..=15 {
        let bytes = if ports < 8 { 9 } else { 11 };
        assert!(hub(bytes, ports, 2));
        assert!(!hub(bytes + 1, ports, 2));
        assert_eq!(hub(bytes - 1, ports, 2), ports == 8);
        assert_eq!(hub(bytes, ports, 1), ports < 8);
    }
    assert!(!hub(9, 0, 2));
    assert!(!hub(11, 16, 3));
    assert!(!hub(11, 9, 17));
}

pub(crate) fn configuration(bytes: &[u8]) -> bool {
    if bytes.len() < 9
        || bytes[..2] != [9, 2]
        || usize::from(u16::from_le_bytes([bytes[2], bytes[3]])) != bytes.len()
        || bytes[4] == 0
        || bytes[5] == 0
        || bytes[7] & 0x80 == 0
    {
        return false;
    }
    let mut rest = &bytes[9..];
    let mut interfaces = [false; 256];
    let mut active = false;
    let (mut count, mut remaining) = (0usize, 0u8);
    let mut endpoints = 0u32;
    while let Some(&size) = rest.first() {
        if size < 2 || usize::from(size) > rest.len() {
            return false;
        }
        let (part, tail) = rest.split_at(usize::from(size));
        rest = tail;
        match part[1] {
            1 | 2 => return false,
            4 => {
                if size < 9 || remaining != 0 {
                    return false;
                }
                remaining = part[4];
                active = part[3] == 0;
                let seen = &mut interfaces[usize::from(part[2])];
                if active {
                    if *seen {
                        return false;
                    }
                    *seen = true;
                    count += 1;
                } else if !*seen {
                    return false;
                }
            }
            5 => {
                if size < 7 || remaining == 0 {
                    return false;
                }
                remaining -= 1;
                let address = part[2];
                if address & 0x70 != 0 || address & 15 == 0 {
                    return false;
                }
                if active {
                    let bit = 1 << ((address & 15) * 2 + (address >> 7));
                    if endpoints & bit != 0 {
                        return false;
                    }
                    endpoints |= bit;
                }
            }
            _ => {}
        }
    }
    count == usize::from(bytes[4]) && remaining == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEYBOARD: [u8; 34] = [
        9, 2, 34, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 1, 3, 1, 1, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22,
        63, 0, 7, 5, 0x81, 3, 8, 0, 10,
    ];

    #[test]
    fn endpoint_limits_are_specific_to_the_negotiated_speed() {
        for (speed, control, bulk, interrupt) in [
            (1, 16, 64, 64),
            (2, 8, 0, 8),
            (3, 64, 512, 1024),
            (4, 9, 1024, 1024),
        ] {
            assert!(ep0(speed, control));
            assert!(!ep0(speed, 0) && !ep0(speed, control + 1));
            assert_eq!(bulk_packet(speed, bulk), speed != 2);
            assert!(!bulk_packet(speed, bulk + 1));
            assert!(interrupt_packet(speed, interrupt, 16));
            assert!(!interrupt_packet(speed, interrupt + 1, 1));
            assert!(!interrupt_packet(speed, interrupt, 0));
            assert_eq!(interrupt_packet(speed, interrupt, 17), speed <= 2);
        }
        assert!(!bulk_packet(2, 8));
    }

    #[test]
    fn whole_configuration_is_required_before_binding() {
        assert!(configuration(&KEYBOARD));
        for n in 0..KEYBOARD.len() {
            assert!(!configuration(&KEYBOARD[..n]));
        }
        for (index, bad) in [
            (0, 0),
            (1, 1),
            (2, 33),
            (4, 2),
            (5, 0),
            (7, 0),
            (9, 1),
            (12, 1),
            (13, 0),
            (13, 2),
            (18, 19),
            (27, 8),
            (29, 0x80),
            (29, 0xa1),
        ] {
            let mut cfg = KEYBOARD;
            cfg[index] = bad;
            assert!(!configuration(&cfg), "offset {index}");
        }
    }

    #[test]
    fn alternate_setting_can_reuse_a_default_endpoint() {
        let mut cfg = KEYBOARD.to_vec();
        cfg.extend_from_slice(&KEYBOARD[9..]);
        cfg[2] = cfg.len() as u8;
        cfg[37] = 1; // interface 0, alternate 1
        assert!(configuration(&cfg));
        cfg[37] = 0;
        assert!(!configuration(&cfg));
        cfg[36] = 1;
        cfg[4] = 2;
        assert!(!configuration(&cfg));
        cfg[54] = 0x01; // opposite direction
        assert!(configuration(&cfg));
    }
}
