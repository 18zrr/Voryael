//! Volatile Live sessions and explicitly provisioned persistent profiles.
use super::{block, clock, diagnostics, VolumeDevice};
use voryael_storage::{
    ext4::PrivateProfile,
    live::{temporary, Medium, MARKER, SECTORS, START},
    vfs::AccountVolume,
    BlockDevice, FsError,
};

fn attach(volume: PrivateProfile, medium: super::Medium) -> Result<(), FsError> {
    super::attach("/", volume, medium)
}

pub(crate) fn ram() -> Result<(), FsError> {
    attach(temporary(clock)?, super::Medium::Ram)?;
    diagnostics::println("[fs] ext4 in RAM; changes are temporary");
    Ok(())
}

fn developer(capacity: usize) -> Result<(), FsError> {
    let mut tag = [0; 512];
    VolumeDevice::readonly(0, capacity).read_block(MARKER, &mut tag)?;
    let uuid = Medium::Developer.identify(&tag, capacity)?;
    let dev = VolumeDevice {
        start: START,
        count: SECTORS,
        writable: true,
    };
    let mut fs = PrivateProfile::mount(dev, uuid, 1000, clock)?;
    // Keep the reboot diagnostic confined to developer images.
    let counter = (|| match fs.resolve_unique("counter.txt") {
        Ok(id) if fs.stat(id)? == (4, false) => {
            let bytes = fs.read_range(id, 0, 4)?;
            let n = u32::from_le_bytes(bytes.try_into().map_err(|_| FsError::IoError)?)
                .saturating_add(1);
            fs.write(id, &n.to_le_bytes())?;
            Ok(n)
        }
        Err(FsError::FileNotFound) => fs
            .create_with_data("counter.txt", &1u32.to_le_bytes())
            .map(|_| 1),
        _ => Err(FsError::InvalidPath),
    })();
    attach(fs, super::Medium::Developer)?;
    if let Ok(n) = counter {
        diagnostics::puts("[fs] ext4 mounted; boot count = ");
        diagnostics::put_hex(n.into());
        diagnostics::puts("\n");
    } else {
        diagnostics::println("[fs] ext4 mounted; boot counter unavailable");
    }
    if capacity >= super::EXT4_BASE_LBA + super::EXT4_BLOCKS {
        super::init_fat32();
        super::init_ntfs();
        super::init_ext4();
    }
    Ok(())
}

pub(super) fn start(args: &str) {
    let mut requests = args
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("persist="));
    let disk = args
        .split_ascii_whitespace()
        .any(|s| s.starts_with("disk="));
    let result = match (requests.next(), requests.next()) {
        (Some("usb"), None) if !disk => crate::xhci::live_volume()
            .and_then(|(dev, uuid)| PrivateProfile::mount(dev, uuid, 1000, clock))
            .and_then(|fs| attach(fs, super::Medium::Usb))
            .map(|()| diagnostics::println("[fs] persistent USB ext4 mounted")),
        (Some("local"), None) => block::capacity()
            .ok_or(FsError::IoError)
            .and_then(developer),
        // Test harnesses opt in at VM creation. Ordinary Live boots never
        // probe writable filesystems on local disks.
        (None, None) if !disk => match crate::ata::identify() {
            Some((capacity, model, serial))
                if model == "QEMU HARDDISK" && serial == "VORYAEL-EXT4" =>
            {
                developer(capacity)
            }
            _ => return volatile(),
        },
        (None, None) => return volatile(),
        _ => Err(FsError::InvalidPath),
    };
    if let Err(error) = result {
        diagnostics::record(format_args!("[fs] persistent profile refused: {error}\n"), true);
        crate::notifications::post("Storage", "Persistence unavailable. Changes are temporary.");
        volatile();
    }
}

fn volatile() {
    if let Err(error) = ram() {
        diagnostics::record(format_args!("[fs] RAM profile failed: {error}\n"), true);
    }
}
