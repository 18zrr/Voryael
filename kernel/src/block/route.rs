//! Allocation-free boot and installer disk selection. Keep the same grammar
//! during early installed boot, driver attachment and installer rescans.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Route {
    Ata,
    Nvme([u8; 3], u32),
    Sata([u8; 3]),
}

impl Route {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text == "ata" {
            return Some(Self::Ata);
        }
        let (driver, rest) = text.split_once('@')?;
        let (bdf, number) = rest.split_once('/')?;
        let (bus, device) = bdf.split_once(':')?;
        let (slot, function) = device.split_once('.')?;
        let hex = |field: &str, width| {
            (field.len() == width && field.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| u8::from_str_radix(field, 16).ok())?
        };
        let address = [hex(bus, 2)?, hex(slot, 2)?, hex(function, 1)?];
        if address[1] >= 32 || address[2] >= 8 {
            return None;
        }
        match driver {
            "ahci" if number == "0" => Some(Self::Sata(address)),
            "nvme" if !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit()) => {
                let ns = number.parse().ok()?;
                (ns != u32::MAX).then_some(Self::Nvme(address, ns))
            }
            _ => None,
        }
    }

    pub(super) fn boot(args: &str) -> Result<Self, &'static str> {
        let mut choices = args
            .split_ascii_whitespace()
            .filter_map(|s| s.strip_prefix("disk="));
        let first = choices.next().unwrap_or("ata");
        if choices.next().is_some() {
            return Err("ambiguous disk selection");
        }
        Self::parse(first).ok_or("invalid disk selection")
    }
}

#[cfg(test)]
mod tests {
    use super::Route;

    #[test]
    fn no_explicit_error_can_revert_to_the_default_disk() {
        assert_eq!(Route::boot("voryael"), Ok(Route::Ata));
        assert_eq!(Route::boot("disk=ata persist=local"), Ok(Route::Ata));
        assert_eq!(
            Route::boot("disk=ahci@00:1f.2/0"),
            Ok(Route::Sata([0, 31, 2]))
        );
        assert_eq!(
            Route::boot("voryael disk=nvme@ff:1F.7/4294967294 persist=local"),
            Ok(Route::Nvme([255, 31, 7], u32::MAX - 1))
        );
        for s in [
            "disk=ata disk=ata",
            "disk=ata\tdisk=nvme@00:03.0/1",
            "disk= disk=ata",
            "disk=",
            "disk=ata1",
            "disk=foo",
            "disk=nvme@00:04.0/0",
            "disk=nvme@00:04.0/0001",
            "disk=nvme@00:04.0/+1",
            "disk=nvme@00:04.0/",
            "disk=nvme@00:04.0/4294967295",
            "disk=nvme@00:04.0/4294967296",
            "disk=nvme@1:04.0/1",
            "disk=nvme@+1:04.0/1",
            "disk=nvme@00:20.0/1",
            "disk=nvme@00:1f.8/1",
            "disk=ahci@00:1f.2/1",
            "disk=ahci@00:1f.2/00",
            "disk=ahci@00:1f.2/0/",
            "disk=ahci@00:1f.2/0x0",
        ] {
            assert!(Route::boot(s).is_err(), "{s}");
        }
    }
}
