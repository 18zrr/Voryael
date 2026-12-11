//! Offline setup and installed-session entry. No shell is running at either prompt.
use crate::{
    ata, framebuffer as fb,
    keyboard::{self, Key},
};
use alloc::{format, string::String, vec::Vec};
use argon2::{Algorithm, Argon2, Params, Version};
#[cfg(feature = "installed-system")]
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const SECTORS: usize = 192 * 2048;
// Separate GPT partition, outside both user volumes and the ESP.
const ACCOUNT_LBA: u32 = 2048;
const MAGIC: &[u8; 8] = b"VACCOUNT";
use core::sync::atomic::Ordering::Relaxed;
static SPANISH: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "installed-system")]
static SESSION: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0);

fn language<'a>(en: &'a str, es: &'a str) -> &'a str {
    if SPANISH.load(Relaxed) {
        es
    } else {
        en
    }
}
#[cfg(feature = "installer-media")]
static NETWORK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn screen(title: &str, detail: &str) {
    crate::display::gpu::firmware_console();
    crate::diagnostics::serial_puts(title);
    crate::diagnostics::serial_puts("\n");
    fb::clear(0x171527);
    fb::text(32, 30, title, 0xddd4ff);
    for (i, line) in detail.lines().enumerate() {
        fb::text(32, 84 + 24 * i, line, 0xffffff);
    }
}

fn key() -> Key {
    loop {
        crate::usb::poll();
        #[cfg(feature = "installer-media")]
        if NETWORK.load(Relaxed) {
            crate::net::poll();
        }
        keyboard::poll();
        while let Some(e) = keyboard::take_event() {
            if e.pressed && !e.repeat {
                return e.key;
            }
        }
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}

fn input(title: &str, hint: &str, secret: bool) -> Zeroizing<Vec<u8>> {
    screen(title, hint);
    let mut value = Zeroizing::new(Vec::with_capacity(64));
    loop {
        match key() {
            Key::Enter => {
                keyboard::flush();
                return value;
            }
            Key::Backspace => {
                value.pop();
            }
            Key::Char(c @ 32..=126) if value.len() < 64 => value.push(c),
            _ => continue,
        }
        fb::fill_rect(32, 200, 600, 28, 0x171527);
        if secret {
            fb::text(32, 200, &"*".repeat(value.len()), 0xffffff);
        } else if let Ok(s) = core::str::from_utf8(&value) {
            fb::text(32, 200, s, 0xffffff);
        }
    }
}

fn digest(password: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, &'static str> {
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|_| "Invalid KDF settings")?;
    let mut out = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut out[..])
        .map_err(|_| "Credential hashing failed")?;
    Ok(out)
}

fn describe() -> String {
    match ata::identify() {
        Some((count, model, serial)) => format!(
            "ATA primary master: {model}\nSerial: {serial}\nSize: {} MiB",
            count / 2048
        ),
        None => String::from("No supported ATA primary master"),
    }
}

pub(crate) fn disks() {
    screen(
        "Disks - read-only inspection",
        &format!(
            "{}\n{}Press Enter to return",
            describe(),
            crate::fs::inspect_gpt()
        ),
    );
    while key() != Key::Enter {}
    keyboard::flush();
}

#[cfg(feature = "installer-media")]
fn install(ui: &mut ui::Ui) -> Result<(), &'static str> {
    let payload = crate::limine::module_bytes(0).ok_or("Missing offline disk payload")?;
    if payload.len() != SECTORS * 512 || &payload[512..520] != b"EFI PART" {
        return Err("Invalid disk payload");
    }
    let target = ui.select_disk()?;
    let plan = format!(
        "{}\nGPT: BIOS / {} / 2 x 16 MiB v5 / FAT32 ESP\n{}",
        describe(),
        language("accounts", "cuentas"),
        language(
            "Type the target serial to select it:",
            "Escriba el numero de serie del disco:"
        )
    );
    if ui.input(1, "Select disk", &plan, false, "Select")?.as_slice() != target.2.as_bytes() {
        return Err("Target not selected");
    }
    loop {
        let settings = format!("Account prompts: {}\nKeyboard: {}\nClock: firmware RTC\nDesktop and system applications: included on this media",
            language("English", "Español"), keyboard_layout());
        match ui.menu(
            "System settings",
            &settings,
            &["Account language", "Keyboard", "Cancel", "Continue"],
            &[Key::Char(b'e'), Key::Char(b'k'), Key::Escape, Key::Enter],
        ) {
            0 => {
                SPANISH.fetch_xor(true, Relaxed);
            }
            1 => {
                keyboard::COLEMAK.fetch_xor(true, Relaxed);
            }
            3 => break,
            _ => return Err("Cancelled"),
        }
    }
    let mut record = [0u8; 512];
    record[..8].copy_from_slice(MAGIC);
    record[200] = u8::from(keyboard::COLEMAK.load(Relaxed));
    record[201] = u8::from(SPANISH.load(Relaxed));
    for slot in 0..2 {
        let name = ui.input(
            3,
            "Create local account",
            if slot == 0 {
                language(
                    "Username (1-24 lowercase letters/digits)",
                    "Usuario: 1-24 letras minusculas o numeros",
                )
            } else {
                language(
                    "Second username; Enter to skip",
                    "Segundo usuario; Intro para omitir",
                )
            },
            false,
            "Continue",
        )?;
        if slot == 1 && name.is_empty() {
            break;
        }
        if name.is_empty()
            || name.len() > 24
            || !name
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            || name.as_slice() == b"root"
            || (slot == 1 && record[16..40].starts_with(&name) && record[8] as usize == name.len())
        {
            return Err("Invalid or duplicate username");
        }
        let password = ui.input(
            3,
            "Create password",
            language(
                "Use 12-64 printable characters",
                "Clave: entre 12 y 64 caracteres",
            ),
            true,
            "Continue",
        )?;
        if password.len() < 12
            || password.as_slice()
                != ui
                    .input(
                        3,
                        "Confirm password",
                        language("Repeat password", "Repita la clave"),
                        true,
                        "Continue",
                    )?
                    .as_slice()
        {
            return Err("Passwords rejected");
        }
        let base = slot * 96;
        record[base + 8] = name.len() as u8;
        record[base + 16..base + 16 + name.len()].copy_from_slice(&name);
        crate::native::fill_random(&mut record[base + 40..base + 56])?;
        let hash = digest(&password, &record[base + 40..base + 56])?;
        record[base + 56..base + 88].copy_from_slice(&hash[..]);
    }
    let names = [0, 96]
        .into_iter()
        .filter(|&base| record[base + 8] != 0)
        .map(|base| {
            core::str::from_utf8(&record[base + 16..base + 16 + usize::from(record[base + 8])])
                .unwrap_or("")
        })
        .collect::<Vec<_>>()
        .join(", ");
    if ui
        .input(
            4,
            "Confirm installation",
            &format!(
                "{}\nGPT / Voryael FS / Limine / offline desktop\nAccounts: {names}\nKeyboard: {}\n{}",
                describe(),
                keyboard_layout(),
                language(
                    "Type ERASE to write the selected blank disk",
                    "Escriba ERASE para instalar en el disco vacio seleccionado",
                )
            ),
            false,
            "Erase disk",
        )?
        .as_slice()
        != b"ERASE"
    {
        return Err("Cancelled");
    }
    if ata::identify().as_ref() != Some(&target) {
        return Err("Disk identity changed");
    }
    let phase = "Checking every sector";
    let mut sector = [0; 512];
    for lba in 0..SECTORS {
        if lba % 1024 == 0 {
            ui.progress(phase, lba, SECTORS)?;
        }
        ata::read_sector(lba as u32, &mut sector)?;
        if sector != [0; 512] {
            return Err("Disk contains data; nothing written");
        }
    }
    let phase = "Copying offline payload";
    for (lba, data) in payload.as_chunks::<512>().0.iter().enumerate() {
        if lba % 1024 == 0 {
            if let Err(reason) = ui.progress(phase, lba, SECTORS) {
                ata::flush_cache()?;
                return Err(reason);
            }
        }
        if *data != [0; 512] {
            ata::write_sector(lba as u32, data)?;
        }
    }
    ata::flush_cache()?;
    let phase = "Verifying disk";
    for (lba, data) in payload.as_chunks::<512>().0.iter().enumerate() {
        if lba % 1024 == 0 {
            ui.progress(phase, lba, SECTORS)?;
        }
        ata::read_sector(lba as u32, &mut sector)?;
        if &sector != data {
            return Err("Readback mismatch");
        }
    }
    ui.progress("Publishing verified accounts", SECTORS, SECTORS)?;
    for slot in 0..2 {
        if record[slot * 96 + 8] != 0 {
            crate::fs::prepare_profile(slot).map_err(|_| "Cannot prepare profile")?;
        }
    }
    // Publish login only after the verified payload and profile metadata are durable.
    ata::write_sector(ACCOUNT_LBA, &record)?;
    ata::flush_cache()?;
    ata::read_sector(ACCOUNT_LBA, &mut sector)?;
    if sector != record {
        return Err("Account record readback failed");
    }
    Ok(())
}

#[cfg(feature = "installer-media")]
mod ui;

#[cfg(feature = "installer-media")]
fn keyboard_layout() -> &'static str {
    if keyboard::COLEMAK.load(Relaxed) {
        "Colemak"
    } else {
        "QWERTY"
    }
}

#[cfg(feature = "installer-media")]
pub(crate) fn installer() -> ! {
    use Key::{Char, Enter};
    let mut ui = ui::Ui::new();
    let diagnostics = crate::limine::cmdline().contains("diagnostics");
    let mut event = 0;
    loop {
        let disk = ata::identify();
        let model = disk.as_ref().map_or("No supported disk", |d| d.1.as_str());
        let addr = crate::net::our_ip();
        let net = if addr == [0; 4] {
            "Offline".into()
        } else {
            format!("{}.{}.{}.{}", addr[0], addr[1], addr[2], addr[3])
        };
        let keys = [
            Enter,
            Char(b'o'),
            Char(b'r'),
            Char(b'i'),
            Char(b'e'),
            Char(b'k'),
            Char(b'n'),
            Char(b'w'),
            Char(b'l'),
            Char(b's'),
        ];
        let mut action = ui.welcome(
            &[
                if diagnostics {
                    "Read-only diagnostics"
                } else {
                    "Offline payload"
                },
                model,
                &net,
            ],
            &keys,
        );
        if diagnostics {
            action = match action {
                0 | 1 => {
                    let choice = ui.menu(
                        "Read-only diagnostics",
                        "Inspect the detected hardware.",
                        &["Disks", "Radio", "Back"],
                        &[Char(b'i'), Char(b'w'), Key::Escape],
                    );
                    [3, 7, 10][choice]
                }
                2 | 3 | 7 => action,
                _ => continue,
            };
        } else if action == 1 {
            let options = [
                "Disks", "Language", "Layout", "Network", "Radio", "Load USB", "Save USB", "Back",
            ];
            let hint = format!("{} / {}", language("English", "Español"), keyboard_layout());
            action = 3 + ui.menu("Installer settings", &hint, &options, &keys[3..]);
        }
        match action {
            0 if !diagnostics => {
                let result = install(&mut ui);
                if result.is_err() {
                    event = 2
                }
                ui.finished(result);
            }
            2 => crate::acpi::restart(),
            3 => {
                ui.menu(
                    "Disks - read-only inspection",
                    &format!("{}\n{}", describe(), crate::fs::inspect_gpt()),
                    &["Back"],
                    &[Enter],
                );
                event = 1;
            }
            4 => {
                SPANISH.fetch_xor(true, Relaxed);
            }
            5 => {
                keyboard::COLEMAK.fetch_xor(true, Relaxed);
            }
            6 if !diagnostics => {
                if !NETWORK.load(Relaxed) {
                    crate::e1000::init();
                    let mac = crate::e1000::mac();
                    if mac == [0; 6] {
                        ui.menu(
                            "Wired network unavailable",
                            "No supported Ethernet controller.",
                            &["Back"],
                            &[Enter],
                        );
                        continue;
                    }
                    crate::net::init(mac);
                    NETWORK.store(true, Relaxed);
                }
                crate::net::poll();
                ui.menu(
                    "DHCP requested",
                    "Ethernet only; installation does not require a connection.",
                    &["Back"],
                    &[Enter],
                );
            }
            7 => {
                let info = crate::wifi::snapshot();
                ui.menu(
                    "Wireless status",
                    &format!(
                        "{}\n{}\nWi-Fi connection unavailable",
                        info.adapter, info.ax211_files
                    ),
                    &["Back"],
                    &[Enter],
                );
            }
            8 | 9 if action == 8 || !diagnostics => {
                let Ok(id) = ui.input(
                    2,
                    "USB preferences",
                    "Enter the dedicated USB profile ID",
                    false,
                    "Continue",
                ) else {
                    continue;
                };
                let save = (action == 9).then_some((
                    keyboard::COLEMAK.load(Relaxed) as u8 | ((SPANISH.load(Relaxed) as u8) << 1),
                    event,
                ));
                match crate::xhci::preferences(&id, save) {
                    Ok((layout, status)) => {
                        keyboard::COLEMAK.store(layout & 1 != 0, Relaxed);
                        SPANISH.store(layout & 2 != 0, Relaxed);
                        ui.menu(
                            "USB preferences verified",
                            ["Started", "Inspected disks", "Installation stopped"][status as usize],
                            &["Back"],
                            &[Enter],
                        );
                    }
                    Err(e) => {
                        ui.menu("USB preferences unavailable", e, &["Back"], &[Enter]);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(feature = "installed-system")]
pub(crate) fn login() {
    authenticate(false);
    crate::updater::login();
}

#[cfg(feature = "installed-system")]
pub(crate) fn session_owner() -> bool {
    SESSION.load(Relaxed) == 1000
}

#[cfg(feature = "installed-system")]
pub(crate) fn lock() {
    // The desktop, native process broker and shell run on this cooperative
    // task. Do not yield or dispatch window events until the owner returns.
    keyboard::flush();
    crate::mouse::flush_events();
    authenticate(true);
    crate::mouse::flush_events();
    crate::wm::invalidate();
    crate::wm::render_now();
}

#[cfg(feature = "installed-system")]
fn authenticate(locked: bool) {
    loop {
        let mut record = [0; 512];
        if ata::read_sector(ACCOUNT_LBA, &mut record).is_err() || &record[..8] != MAGIC {
            screen(
                "Installation incomplete",
                "No session available. Reboot to installation media.",
            );
            while key() != Key::Enter {}
            crate::acpi::restart();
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
            let uid = 1000 + s as u16;
            if (locked && SESSION.load(Relaxed) == uid)
                || (!locked && crate::fs::mount_account(uid).is_ok())
            {
                SESSION.store(uid, Relaxed);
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
