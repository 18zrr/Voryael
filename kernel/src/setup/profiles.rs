//! Credentials never pass through a command string, application or renderer.
//! A transfer record carries one opt-in, independently sealed station profile.
use super::{digest, language as tr, ui::Ui, Record, Result};
use crate::wifi;
use crate::allocator::try_format;
use alloc::vec::Vec;
use voryael_install_ui::Step;
use wlan::{
    ie::Security,
    profile::{self, Credentials},
};
use zeroize::Zeroizing;

const END: usize = 328 + profile::ONE;
pub(super) fn valid_transfer(record: &Record) -> bool {
    record[308..] == [0; 204]
        || (&record[308..312] == b"VWT1"
            && record[312..328] != [0; 16]
            && record[328..352] != [0; 24]
            && record[352..END].iter().any(|&b| b != 0)
            && record[END..].iter().all(|&b| b == 0))
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    crate::native::fill_random(&mut bytes)?;
    Ok(bytes)
}

#[cfg(feature = "installer-media")]
fn transfer(ui: &mut Ui, record: &mut Record) -> Result<()> {
    let p = wifi::current().ok_or("Connect to Wi-Fi before transferring a profile")?;
    let code = ui
        .ask(
            Step::Password,
            "Transfer Wi-Fi",
            "Choose a separate passphrase (12+ characters). Enter it again on first boot.",
            true,
            "Encrypt",
        )
        .ok_or("Transfer cancelled")?;
    if code.len() < 12 {
        return Err("Transfer passphrase too short");
    }
    let confirm = ui
        .ask(
            Step::Password,
            "Confirm transfer",
            "Repeat your transfer passphrase.",
            true,
            "Encrypt",
        )
        .ok_or("Transfer cancelled")?;
    if !bool::from(subtle::ConstantTimeEq::ct_eq(&code[..], &confirm[..])) {
        return Err("Transfer passphrases do not match");
    }
    let salt = random::<16>()?;
    let key = digest(&code, &salt)?;
    let sealed =
        profile::seal(&[p], &key, random()?, profile::TRANSFER).ok_or("Cannot protect profile")?;
    record[308..312].copy_from_slice(b"VWT1");
    record[312..328].copy_from_slice(&salt);
    record[328..END].copy_from_slice(&sealed);
    ui.message = "Encrypted transfer selected".into();
    Ok(())
}
#[cfg(feature = "installed-system")]
pub(super) fn receive(ui: &mut Ui, record: &Record) -> Option<Credentials> {
    if &record[308..312] != b"VWT1" {
        return None;
    }
    loop {
        let code=ui.ask(Step::Password,"Import Wi-Fi","Enter the transfer passphrase to save and connect as the first user. Esc skips import.",true,"Import")?;
        if code.len() < 12 {
            ui.message = "Transfer passphrase too short".into();
            continue;
        }
        let key = digest(&code, &record[312..328]).ok()?;
        if let Some(mut rows) = profile::open(&record[328..END], &key, profile::TRANSFER) {
            return rows.pop();
        }
        ui.message = "Invalid passphrase or damaged transfer".into();
    }
}

fn join(ui: &mut Ui, mut ssid: Vec<u8>, mut mode: Security) -> Result<()> {
    if ssid.is_empty() {
        let mut entered = ui
            .ask(
                Step::Password,
                "Hidden network",
                "SSID (1–32 bytes)",
                false,
                "Continue",
            )
            .ok_or("Cancelled")?;
        ssid = core::mem::take(&mut *entered);
        mode = match ui.pick(
            Step::Default,
            "Security",
            "Choose the network's security mode.",
            &["WPA3-Personal", "WPA2-Personal", "Open", "Back"],
        ) {
            0 => Security::Wpa3Sae,
            1 => Security::Wpa2Psk,
            2 => Security::Open,
            _ => return Ok(()),
        };
    }
    let pass = match mode {
        Security::Open => Zeroizing::new(Vec::new()),
        Security::Wpa2Psk | Security::Wpa3Sae => ui
            .ask(
                Step::Password,
                "Wi-Fi password",
                mode.name(),
                true,
                "Connect",
            )
            .ok_or("Cancelled")?,
        _ => return Err("Unsupported security"),
    };
    wifi::connect(Credentials::new(&ssid, &pass, mode).ok_or("Invalid network or password length")?)
}

pub(super) fn wireless(ui: &mut Ui, _record: &mut Record) {
    let mut page = 0;
    loop {
        let mut rows = wifi::networks();
        if page >= rows.len() {
            page = 0
        }
        let mut labels = [""; 8];
        labels[0] = tr("Scan / refresh", "Buscar / actualizar");
        labels[1] = tr("Hidden network", "Red oculta");
        let visible = &rows[page..(page + 3).min(rows.len())];
        for (label, r) in labels[2..].iter_mut().zip(visible) {
            *label = &r.0;
        }
        let more = 2 + visible.len();
        if rows.len() > 3 {
            labels[more] = "More networks";
        }
        let options = more + usize::from(rows.len() > 3);
        labels[options] = "Options";
        labels[options + 1] = tr("Back", "Volver");
        let detail = try_format(format_args!("{}\n{}", wifi::snapshot().adapter, wifi::summary()));
        let choice = ui.network_menu(
            Step::Default,
            "Wi-Fi",
            detail.as_deref().unwrap_or("Insufficient memory"),
            &labels[..options + 2],
        );
        let outcome = match choice {
            super::ui::REFRESH => continue,
            0 => wifi::scan(),
            1 => join(ui, Vec::new(), Security::Open),
            i if i < more => {
                let (_, ssid, security) = rows.swap_remove(page + i - 2);
                join(ui, ssid, security)
            }
            i if i < options => {
                page += 3;
                continue;
            }
            i if i == options => {
                #[cfg(feature = "installer-media")]
                let extra = if &_record[308..312] == b"VWT1" {
                    "Remove transfer"
                } else {
                    "Transfer to first user"
                };
                #[cfg(not(feature = "installer-media"))]
                let extra = "Power save";
                match ui.pick(
                    Step::Default,
                    "Wi-Fi",
                    &wifi::status(),
                    &["Disconnect", "Radio off", extra, "Back"],
                ) {
                    0 => {
                        wifi::disconnect();
                        Ok(())
                    }
                    1 => wifi::radio(false),
                    #[cfg(feature = "installer-media")]
                    2 if &_record[308..312] == b"VWT1" => {
                        _record[308..].fill(0);
                        Ok(())
                    }
                    #[cfg(feature = "installer-media")]
                    2 => transfer(ui, _record),
                    #[cfg(not(feature = "installer-media"))]
                    2 => wifi::power(!wifi::power_saving()),
                    _ => continue,
                }
            }
            _ => return,
        };
        if let Err(e) = outcome {
            ui.message = try_format(format_args!("{e}")).unwrap_or_default();
        }
        crate::net::poll();
    }
}

#[cfg(feature = "installed-system")]
pub(crate) use installed::*;
#[cfg(feature = "installed-system")]
mod installed {
    use super::*;
    use voryael_storage::FsError;
    const FILE: &str = "wifi.profiles";
    static KEY: crate::sync::SpinLock<Option<Zeroizing<[u8; 32]>>> =
        crate::sync::SpinLock::new(None);

    pub(crate) fn lock() {
        *KEY.lock() = None;
    }

    pub(crate) fn unlock(password: &[u8], salt: &[u8]) -> Result<()> {
        // Never derive an encryption key from the on-disk password verifier.
        if salt.len() != 16 { return Err("Invalid account salt"); }
        let mut domain = [0; profile::ACCOUNT.len() + 16];
        domain[..profile::ACCOUNT.len()].copy_from_slice(profile::ACCOUNT);
        domain[profile::ACCOUNT.len()..].copy_from_slice(salt);
        *KEY.lock() = Some(digest(password, &domain)?);
        Ok(())
    }
    fn load() -> Result<Vec<Credentials>> {
        let file = crate::fs::volume(|fs| {
            let id = match fs.resolve_unique(FILE) {
                Ok(id) => id,
                Err(FsError::FileNotFound) => return Ok(None),
                Err(e) => return Err(e),
            };
            if fs.stat(id)?.0 > profile::MAX as u64 {
                return Err(FsError::InvalidPath);
            }
            fs.contents(id).map(Some)
        })
        .map_err(|_| "Cannot read private Wi-Fi profiles")?;
        let Some(file) = file else {
            return Ok(Vec::new());
        };
        let key = KEY.lock();
        profile::open(
            &file,
            key.as_ref().ok_or("Profile locked")?,
            profile::ACCOUNT,
        )
        .ok_or("Invalid Wi-Fi profile authentication")
    }
    fn write(rows: &[Credentials]) -> Result<()> {
        let bytes = profile::seal(
            rows,
            KEY.lock().as_ref().ok_or("Profile locked")?,
            random()?,
            profile::ACCOUNT,
        )
        .ok_or("Profile encryption failed")?;
        crate::fs::volume(|fs| match fs.resolve_unique(FILE) {
            Ok(id) => fs.write(id, &bytes),
            Err(FsError::FileNotFound) => fs.create_with_data(FILE, &bytes).map(|_| ()),
            Err(e) => Err(e),
        })
        .map_err(|_| "Cannot save private Wi-Fi profiles")
    }
    pub(crate) fn save(p: Credentials) -> Result<()> {
        let mut rows = load()?;
        rows.retain(|r| r.ssid != p.ssid);
        if rows.len() == profile::LIMIT {
            return Err("Forget a saved network first");
        }
        rows.try_reserve(1).map_err(|_| "Insufficient memory to save Wi-Fi profile")?;
        rows.push(p);
        write(&rows)
    }
    pub(crate) fn restore() {
        match load() {
            Ok(mut profiles) => {
                if let Some(p) = profiles.pop() {
                    if let Err(e) = wifi::connect(p) {
                        crate::notifications::post("Settings", e)
                    }
                }
            }
            Err(e) => crate::notifications::post("Settings", e),
        }
    }
    pub(crate) fn action(op: &str, selected: Option<(Vec<u8>, Security)>) -> Result<()> {
        if op == "save" {
            return save(wifi::current().ok_or("Connect before saving")?);
        }
        if matches!(op, "static" | "priority") && !crate::setup::session_owner() {
            return Err("Only the owner can change interface policy");
        }
        crate::wm::suspend_session();
        crate::keyboard::flush();
        crate::mouse::isolate();
        let result = prompt(op, selected);
        crate::mouse::isolate();
        crate::wm::invalidate();
        crate::wm::render_now();
        result
    }
    fn prompt(op: &str, selected: Option<(Vec<u8>, Security)>) -> Result<()> {
        let ask = |title: &str, hint: &str, secret| {
            crate::setup::field(title, hint, secret, true).ok_or("Cancelled")
        };
        if matches!(op, "static" | "priority") {
            let (id, priority) = crate::net::selection();
            let (title, hint) = if op == "static" {
                ("Static IPv4", "IPv4/prefix  gateway  DNS")
            } else {
                ("Routing priority", "0–255 (higher is preferred)")
            };
            let entry = ask(title, &try_format(format_args!("#{id} ({priority})   {hint}"))?, false)?;
            let value = core::str::from_utf8(&entry).map_err(|_| "Invalid configuration")?;
            return crate::net::tools::configure(&try_format(format_args!("{op} {id} {value}"))?);
        }
        let (ssid, mode) = match selected.filter(|r| !r.0.is_empty()) {
            Some(p) => p,
            None => {
                let mut entered = ask("Wi-Fi network", "SSID (1–32 bytes)", false)?;
                let ssid = core::mem::take(&mut *entered);
                if op == "saved" || op == "forget" {
                    let mut rows = load()?;
                    let idx = rows
                        .iter()
                        .position(|p| p.ssid == ssid)
                        .ok_or("No matching saved network")?;
                    let profile = rows.remove(idx);
                    return if op == "saved" {
                        wifi::connect(profile)
                    } else {
                        write(&rows)?;
                        wifi::forget(&ssid);
                        Ok(())
                    };
                }
                let mode = match ask("Wi-Fi security", "3 = WPA3    2 = WPA2    0 = open", false)?
                    .as_slice()
                {
                    b"3" => Security::Wpa3Sae,
                    b"2" => Security::Wpa2Psk,
                    b"0" => Security::Open,
                    _ => return Err("Unknown security mode"),
                };
                (ssid, mode)
            }
        };
        let pass = match mode {
            Security::Open => Zeroizing::new(Vec::new()),
            Security::Wpa2Psk | Security::Wpa3Sae => ask(
                "Wi-Fi password",
                &try_format(format_args!("{}  /  {}", mode.name(), wifi::display_ssid(&ssid)))?,
                true,
            )?,
            _ => return Err("Unsupported security"),
        };
        wifi::connect(
            Credentials::new(&ssid, &pass, mode).ok_or("Invalid SSID or password length")?,
        )
    }
}
