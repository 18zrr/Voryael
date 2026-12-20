//! Standalone installer and installed authentication. Only the boot service
//! can publish a root locator; the renderer never receives a disk handle.
use crate::{
    block,
    keyboard::{self, Key},
};
use alloc::format;
#[cfg(feature = "installed-system")]
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
#[cfg(feature = "installed-system")]
use subtle::ConstantTimeEq;
#[cfg(feature = "ext4-qualification")]
use voryael_fs::partition::install::Layout;
use zeroize::Zeroizing;
#[cfg(feature = "installer-media")]
mod deploy;
#[cfg(feature = "installer-media")]
mod install;
#[cfg(any(feature = "installer-media", feature = "installed-system"))]
pub(crate) mod profiles;
#[cfg(any(feature = "installer-media", feature = "installed-system"))]
mod ui;
#[cfg(feature = "installer-media")]
pub(crate) use install::installer;
#[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
mod first_run;

const ACCOUNT_LBA: u32 = 2048;
const PENDING: &[u8; 8] = b"VOOBE001";
const PENDING_ROOT: &[u8; 8] = b"VINITEXT";
const ROOT_MAGIC: &[u8; 8] = b"VROOTEXT";
#[cfg(feature = "ext4-qualification")]
const MAGIC: &[u8; 8] = b"VACCEXT4";
#[cfg(not(feature = "ext4-qualification"))]
const MAGIC: &[u8; 8] = b"VACCOUNT";
static SPANISH: AtomicBool = AtomicBool::new(false);
static NETWORK: AtomicBool = AtomicBool::new(false);
static SESSION: AtomicU16 = AtomicU16::new(0);
#[cfg(feature = "installed-system")]
static HOST: crate::sync::SpinLock<String> = crate::sync::SpinLock::new(String::new());
#[cfg(feature = "installed-system")]
pub(crate) fn hostname() -> String {
    let host = HOST.lock();
    if host.is_empty() {
        "Voryael".into()
    } else {
        host.clone()
    }
}
type Record = [u8; 512];
type Result<T> = core::result::Result<T, &'static str>;

fn language<'a>(en: &'a str, es: &'a str) -> &'a str {
    if SPANISH.load(Relaxed) {
        es
    } else {
        en
    }
}
fn profile_uuid(record: &Record, slot: usize) -> [u8; 16] {
    record[208 + slot * 16..224 + slot * 16].try_into().unwrap()
}

#[cfg(feature = "ext4-qualification")]
pub(crate) fn account_layout(
    sectors: usize,
    record: &Record,
) -> core::result::Result<Layout, voryael_fs::FsError> {
    if &record[256..260] != b"SET1" {
        return Layout::new(sectors, record[104] != 0);
    }
    let dual = record[202] == 2;
    if !matches!(record[202], 1 | 2) || (&record[..8] == MAGIC && dual != (record[104] != 0)) {
        return Err(voryael_fs::FsError::InvalidMagicNumber);
    }
    let second = u32::from_le_bytes(record[304..308].try_into().unwrap()) as usize;
    if !dual && second != 16 {
        return Err(voryael_fs::FsError::InvalidBlockNumber);
    }
    Layout::with_second(sectors, second)
}

#[cfg(feature = "ext4-qualification")]
fn publish(record: &Record) -> Result<()> {
    let mut locator = [0; 512];
    locator[..8].copy_from_slice(if &record[..8] == PENDING {
        PENDING_ROOT
    } else {
        ROOT_MAGIC
    });
    locator[8..24].copy_from_slice(&record[240..256]);
    locator[24..56].copy_from_slice(&voryael_update::hash(record));
    block::write_sector(ACCOUNT_LBA, &locator)?;
    block::flush_cache()?;
    let mut cold = [0; 512];
    block::read_sector(ACCOUNT_LBA, &mut cold)?;
    if cold != locator {
        return Err("Root locator readback failed");
    }
    Ok(())
}

fn screen(title: &str, detail: &str) {
    crate::display::gpu::firmware_console();
    crate::diagnostics::serial_puts(&format!("{title}\n"));
    crate::framebuffer::clear(0x171527);
    crate::framebuffer::text(32, 30, title, 0xddd4ff);
    for (i, line) in detail.lines().enumerate() {
        crate::framebuffer::text(32, 84 + 24 * i, line, 0xffffff);
    }
}
fn wait_key(mut idle: impl FnMut()) -> Key {
    loop {
        idle();
        crate::usb::poll();
        keyboard::poll();
        while let Some(e) = keyboard::take_event() {
            if e.pressed && !e.repeat && !e.alt && !e.ctrl && !e.super_key {
                return e.key;
            }
        }
        unsafe { core::arch::asm!("hlt") }
    }
}
pub(crate) fn disks() {
    let (report, size, entries) = crate::fs::gpt_report();
    let summary = format!(
        "Selected disk: {} MiB\n{}Press Enter to return",
        size / 2048,
        report
    );
    if crate::wm::disk_surface(&report, size, &entries) {
        crate::diagnostics::serial_puts(&format!("Disks - read-only inspection\n{summary}\n"));
    } else {
        screen("Disks - read-only inspection", &summary);
    }
    while wait_key(|| {}) != Key::Enter {}
    keyboard::flush();
}

fn digest(password: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|_| "Invalid KDF settings")?;
    let mut out = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut out[..])
        .map_err(|_| "Credential hashing failed")?;
    Ok(out)
}
#[cfg(feature = "installed-system")]
fn input(title: &str, hint: &str, secret: bool) -> Zeroizing<Vec<u8>> {
    field(title, hint, secret, false).unwrap_or_default()
}
#[cfg(feature = "installed-system")]
fn field(title: &str, hint: &str, secret: bool, cancel: bool) -> Option<Zeroizing<Vec<u8>>> {
    use crate::framebuffer as fb;
    crate::display::gpu::firmware_console();
    fb::clear(0x171527);
    let (x, y) = crate::wm::authentication_surface(title, hint, secret, cancel);
    crate::diagnostics::serial_puts(&format!("{title}\n"));
    let mut value = Zeroizing::new(Vec::with_capacity(64));
    let mut reveal = false;
    let mut next_clock = 0;
    loop {
        match wait_key(|| {
            if cancel || SESSION.load(Relaxed) != 0 {
                crate::net::poll();
            }
            let now = crate::timer::ticks();
            if now >= next_clock {
                crate::wm::credential_clock();
                next_clock = now + 100;
            }
        }) {
            Key::Enter => {
                fb::fill_rect(x, y, 344, 26, 0x14111f);
                keyboard::flush();
                return Some(value);
            }
            Key::Escape if cancel => {
                keyboard::flush();
                return None;
            }
            Key::F(2) if secret && !cancel => reveal = !reveal,
            Key::Backspace => {
                value.pop();
            }
            Key::Char(c @ 32..=126) if value.len() < 64 => value.push(c),
            _ => continue,
        }
        fb::fill_rect(x, y, 344, 26, 0x14111f);
        let tail = &value[value.len().saturating_sub(20)..];
        if secret && !reveal {
            fb::text(x, y, &"*".repeat(tail.len()), 0xffffff);
        } else if let Ok(s) = core::str::from_utf8(tail) {
            fb::text(x, y, s, 0xffffff);
        }
    }
}
#[cfg(feature = "installed-system")]
pub(crate) fn login() {
    #[cfg(feature = "ext4-qualification")]
    match first_run::start() {
        Ok(true) => {
            crate::updater::login();
            return;
        }
        Ok(false) => {}
        Err(e) => incomplete(e),
    }
    authenticate(false);
    crate::updater::login();
}
#[cfg(feature = "installed-system")]
fn incomplete(reason: &str) -> ! {
    screen(
        "Installation incomplete",
        &format!(
            "{reason}\nPress Enter to restart. Use read-only diagnostics on installation media."
        ),
    );
    while wait_key(|| {}) != Key::Enter {}
    crate::acpi::restart()
}
pub(crate) fn session_owner() -> bool {
    SESSION.load(Relaxed) == 1000
}
#[cfg(feature = "installed-system")]
pub(crate) fn session_uid() -> u16 { SESSION.load(Relaxed) }
#[cfg(feature = "installed-system")]
pub(crate) fn lock() {
    profiles::lock();
    keyboard::flush();
    crate::mouse::flush_events();
    crate::wm::suspend_session();
    authenticate(true);
    crate::mouse::flush_events();
    crate::wm::invalidate();
    crate::wm::render_now();
}
#[cfg(feature = "installed-system")]
fn load_login(record: &mut Record, _locked: bool) -> bool {
    if block::read_sector(ACCOUNT_LBA, record).is_err() {
        return false;
    }
    #[cfg(feature = "ext4-qualification")]
    {
        if &record[..8] != ROOT_MAGIC || record[56..].iter().any(|&b| b != 0) {
            return false;
        }
        let id = record[8..24].try_into().unwrap();
        let Ok(accounts) = crate::fs::load_accounts(id, _locked) else {
            return false;
        };
        if accounts[240..256] != id || voryael_update::hash(&accounts) != record[24..56] {
            return false;
        }
        *record = accounts;
    }
    &record[..8] == MAGIC
}
#[cfg(feature = "installed-system")]
fn activate(record: &Record, slot: usize) -> Result<()> {
    let uid = 1000 + slot as u16;
    crate::fs::mount_account(uid, profile_uuid(record, slot), record)
        .map_err(|_| "Cannot mount this private profile")?;
    SESSION.store(uid, Relaxed);
    if &record[256..260] == b"SET1" {
        let end = 261 + usize::from(record[260].min(28));
        *HOST.lock() = core::str::from_utf8(&record[261..end]).unwrap_or("").into();
        crate::rtc::configure(record[203], record[204], record[205]);
        crate::wm::setup_preferences(record, slot);
        if record[289] == 1 && !NETWORK.swap(true, Relaxed) {
            crate::net::init();
        }
    } else if !NETWORK.swap(true, Relaxed) {
        crate::net::init();
    }
    keyboard::flush();
    Ok(())
}
#[cfg(feature = "installed-system")]
fn authenticate(locked: bool) {
    loop {
        let mut record = [0; 512];
        if !load_login(&mut record, locked) {
            incomplete("The account record could not be verified.");
        }
        keyboard::COLEMAK.store(record[200] == 1, Relaxed);
        SPANISH.store(record[201] == 1, Relaxed);
        let name = input(
            if locked {
                "Session locked"
            } else {
                "Voryael Login"
            },
            language("Username", "Usuario"),
            false,
        );
        let password = input(
            "Password",
            language("Enter your password", "Escriba su clave"),
            true,
        );
        let slot = (0..2).find(|s| {
            let base = s * 96;
            (1..=24).contains(&name.len())
                && usize::from(record[base + 8]) == name.len()
                && record[base + 16..base + 16 + name.len()] == name[..]
        });
        let base = slot.unwrap_or(0) * 96;
        let ok = digest(&password, &record[base + 40..base + 56])
            .is_ok_and(|hash| bool::from(hash[..].ct_eq(&record[base + 56..base + 88])));
        if let Some(s) = slot.filter(|_| ok) {
            if (locked && SESSION.load(Relaxed) == 1000 + s as u16)
                || (!locked && activate(&record, s).is_ok())
            {
                match profiles::unlock(&password, &record[base + 40..base + 56]) {
                    Ok(()) if !locked => profiles::restore(),
                    Err(e) => crate::notifications::post("Settings", e),
                    _ => {}
                }
                keyboard::flush();
                return;
            }
        }
        screen("Login denied", "Try again");
        let start = crate::timer::ticks();
        while crate::timer::ticks() - start < 100 {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }
}
