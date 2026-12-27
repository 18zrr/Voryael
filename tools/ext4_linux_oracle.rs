//! Static init for an independent, disposable Linux guest only.
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

extern "C" {
    fn mount(
        dev: *const c_char,
        path: *const c_char,
        kind: *const c_char,
        flags: c_ulong,
        options: *const c_void,
    ) -> c_int;
    fn umount(path: *const c_char) -> c_int;
    fn reboot(cmd: c_int) -> c_int;
}

fn check(status: c_int) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn attach(dev: &CStr, path: &CStr, kind: &CStr) -> io::Result<()> {
    unsafe {
        check(mount(
            dev.as_ptr(),
            path.as_ptr(),
            kind.as_ptr(),
            0,
            std::ptr::null(),
        ))
    }
}

fn verify() -> io::Result<()> {
    fs::create_dir("/mnt")?;
    attach(c"/dev/vda", c"/mnt", c"ext4")?;
    let meta = fs::metadata("/mnt/profile/private")?;
    if !meta.is_file()
        || (meta.uid(), meta.gid(), meta.mode() & 0o7777) != (1000, 1000, 0o600)
        || fs::read("/mnt/profile/private")? != b"protected"
    {
        return Err(io::Error::other("profile mismatch"));
    }
    let path = "/mnt/profile/linux";
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(b"fromlinux")?;
    std::os::unix::fs::chown(path, Some(1000), Some(1000))?;
    file.sync_all()?;
    drop(file);
    unsafe {
        check(umount(c"/mnt".as_ptr()))?;
    }
    attach(c"/dev/vdb", c"/mnt", c"ext4")?;
    if !fs::metadata("/mnt/wrapped")?.is_dir() {
        return Err(io::Error::other("missing replayed directory"));
    }
    unsafe { check(umount(c"/mnt".as_ptr())) }
}

fn main() {
    attach(c"devtmpfs", c"/dev", c"devtmpfs").unwrap();
    let mut console = File::options().write(true).open("/dev/ttyS0").unwrap();
    match verify() {
        Ok(()) => writeln!(console, "PASS: Linux ext4 read, write and journal replay"),
        Err(e) => writeln!(console, "FAIL: Linux oracle: {e}"),
    }
    .unwrap();
    unsafe {
        reboot(0x4321fedc);
    }
}
