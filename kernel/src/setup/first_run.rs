//! Installed boot only. Native port of LocalPasswordSetup and ThemeSelection.
//! Copyright The Chromium Authors. See LICENSES/chromium-oobe.txt.
use super::ui::text;
use super::{
    account_layout, activate, block, digest, keyboard, language as tr, profile_uuid, publish,
    ui::Ui, Record, Relaxed, Result, ACCOUNT_LBA, MAGIC, PENDING, PENDING_ROOT, ROOT_MAGIC,
    SPANISH,
};
use crate::wm::Wallpaper;
use alloc::format;
use voryael_install_ui::Message;
use voryael_install_ui::{
    Screen,
    Signal::{Act, Show},
    Step,
};
use voryael_update::hash;
use zeroize::Zeroizing;

// Separate from the package banks, system receipt (4029) and boot ticket (4030).
const INTENT: u32 = 4031;

fn intent(pending: &Record, ready: &Record) -> Record {
    let mut tx = [0; 512];
    tx[..8].copy_from_slice(b"VENROLL1");
    tx[8..24].copy_from_slice(&pending[240..256]);
    tx[24..56].copy_from_slice(&hash(pending));
    tx[56..88].copy_from_slice(&hash(ready));
    let checksum = hash(&tx[..480]);
    tx[480..].copy_from_slice(&checksum);
    tx
}
fn save_intent(tx: &Record) -> Result<()> {
    block::write_sector(INTENT, tx)?;
    block::flush_cache()?;
    let mut check = [0; 512];
    block::read_sector(INTENT, &mut check)?;
    if &check != tx {
        return Err("Enrollment receipt readback failed");
    }
    Ok(())
}
fn pending_valid(r: &Record) -> bool {
    &r[..8] == PENDING
        && r[8..200] == [0; 192]
        && &r[256..260] == b"SET1"
        && r[200] <= 1
        && r[201] <= 1
        && r[203] <= 26
        && r[204] <= 2
        && r[205] <= 1
        && r[206] <= 7
        && r[207] <= 1
        && r[260..304] == [0; 44]
        && super::profiles::valid_transfer(r)
        && profile_uuid(r, 0) != [0; 16]
        && (profile_uuid(r, 1) != [0; 16]) == (r[202] == 2)
        && profile_uuid(r, 2) != [0; 16]
        && block::capacity().is_some_and(|n| account_layout(n, r).is_ok())
}

pub(super) fn start() -> Result<bool> {
    let mut locator = [0; 512];
    block::read_sector(ACCOUNT_LBA, &mut locator)?;
    let mut tx = [0; 512];
    block::read_sector(INTENT, &mut tx)?;
    let interrupted =
        &tx[..8] == b"VENROLL1" && tx[88..480] == [0; 392] && hash(&tx[..480]) == tx[480..];
    if &locator[..8] == ROOT_MAGIC && !interrupted {
        return Ok(false);
    }
    let pending_locator = &locator[..8] == PENDING_ROOT && locator[56..] == [0; 456];
    if !pending_locator && !interrupted {
        return Err("No verified installation found");
    }
    let id = if interrupted {
        &tx[8..24]
    } else {
        &locator[8..24]
    };
    let uuid = id.try_into().unwrap();
    let pending =
        crate::fs::load_accounts(uuid, false).map_err(|_| "Cannot verify the system root")?;
    if pending[240..256] != uuid {
        return Err("System UUID mismatch");
    }
    // If replay completed the replacement but power failed during locator
    // publication, complete the exact prepared transaction and require login.
    if interrupted && &pending[..8] == MAGIC && hash(&pending) == tx[56..88] {
        publish(&pending)?;
        save_intent(&[0; 512])?;
        return Ok(false);
    }
    if !pending_locator
        || locator[8..24] != uuid
        || hash(&pending) != locator[24..56]
        || !pending_valid(&pending)
        || (interrupted && tx[24..56] != locator[24..56])
    {
        return Err("First-run binding mismatch");
    }
    keyboard::COLEMAK.store(pending[200] == 1, Relaxed);
    SPANISH.store(pending[201] == 1, Relaxed);
    let mut ui = Ui::new(pending[206]);
    let ready = wizard(&mut ui, &pending)?;
    let transfer = super::profiles::receive(&mut ui, &pending);
    ui.busy(tr("Saving settings", "Guardando ajustes"));
    save_intent(&intent(&pending, &ready))?;
    crate::fs::enroll(uuid, &pending, &ready).map_err(|_| "Account transaction failed")?;
    if crate::fs::load_accounts(uuid, false).map_err(|_| "Cannot reopen system root")? != ready {
        return Err("Account verification failed");
    }
    publish(&ready)?;
    save_intent(&[0; 512])?;
    drop(ui);
    activate(&ready, 0)?;
    if let Some(profile) = transfer {
        if let Err(e) = profile.try_copy()
            .ok_or("Insufficient memory to save Wi-Fi profile")
            .and_then(super::profiles::save)
        {
            crate::notifications::post("Settings", e);
        }
        if let Err(e) = crate::wifi::connect(profile) {
            crate::notifications::post("Settings", e);
        }
    }
    Ok(true)
}

fn next() -> &'static str {
    tr("Continue", "Continuar")
}
fn back() -> &'static str {
    tr("Back", "Volver")
}
fn account(ui: &mut Ui, r: &mut Record, slot: usize) -> Result<bool> {
    let base = slot * 96;
    let title = if slot == 0 {
        tr("Create local account", "Crear cuenta local")
    } else {
        tr("Second account", "Segunda cuenta")
    };
    let Some(name) = ui.ask(
        Screen::LocalPasswordSetup.initial(),
        title,
        tr(
            "Username: 1–24 lowercase letters or digits.",
            "Usuario: 1–24 letras minúsculas o números.",
        ),
        false,
        next(),
    ) else {
        return Ok(false);
    };
    if !(1..=24).contains(&name.len())
        || name.as_slice() == b"root"
        || !name
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        || (slot == 1 && r[8] as usize == name.len() && r[16..40].starts_with(&name))
    {
        ui.message = tr(
            "Invalid or duplicate username.",
            "Usuario incorrecto o duplicado.",
        )
        .into();
        return Ok(false);
    }
    let password = loop {
        let Some(pass) = ui.ask(
            Step::Password,
            tr("Create password", "Crear contraseña"),
            text(Message::LocalPasswordSetupSubtitle),
            true,
            next(),
        ) else {
            return Ok(false);
        };
        if !(4..=16).contains(&pass.len()) || !pass.iter().all(|b| (32..=126).contains(b)) {
            ui.message = tr(
                "Invalid length. Try again.",
                "Longitud incorrecta. Inténtelo de nuevo.",
            )
            .into();
            continue;
        }
        let Some(confirm) = ui.ask(
            Step::Password,
            tr("Confirm password", "Confirmar contraseña"),
            tr("Repeat your password.", "Repita la contraseña."),
            true,
            next(),
        ) else {
            continue;
        };
        if pass.as_slice() == confirm.as_slice() {
            break pass;
        }
        ui.message = tr(
            "Passwords differ. Try again.",
            "Las contraseñas no coinciden.",
        )
        .into();
    };
    if ui.signal("onSubmit") != [Show(Step::Progress), Act("inputPassword")] {
        return Err("Invalid password transition");
    }
    ui.busy(tr("Securing account", "Protegiendo la cuenta"));
    r[base + 8..base + 88].fill(0);
    r[base + 8] = name.len() as u8;
    r[base + 16..base + 16 + name.len()].copy_from_slice(&name);
    crate::native::fill_random(&mut r[base + 40..base + 56])?;
    let key = digest(&password, &r[base + 40..base + 56])?;
    r[base + 56..base + 88].copy_from_slice(&key[..]);
    if slot == 0 {
        super::profiles::unlock(&password, &r[40..56])?;
    }
    Ok(true)
}

fn appearance(ui: &mut Ui, r: &mut Record) -> bool {
    loop {
        let selected = Wallpaper::from_id(r[291]).unwrap_or(Wallpaper::DEFAULT);
        ui.preview(r[290], selected);
        let accent = format!(
            "{}: {}",
            tr("Accent", "Acento"),
            crate::wm::ACCENT_NAMES[r[290] as usize]
        );
        let wallpaper = format!("{}: {}", tr("Wallpaper", "Fondo"), selected.label());
        match ui.pick(
            Screen::ThemeSelection.initial(),
            text(Message::ThemeSelectionScreenTitle),
            "Afterglow",
            &[
                next(),
                &accent,
                &wallpaper,
                tr("Accessibility", "Accesibilidad"),
                back(),
            ],
        ) {
            0 if ui.signal("onNextClicked_") == [Act("next")] => return true,
            1 => r[290] = (r[290] + 1) % 4,
            2 => r[291] = selected.next().id(),
            3 => ui.access(),
            _ if ui.signal("onReturnClicked_") == [Act("return")] => return false,
            _ => {}
        }
    }
}
fn wizard(ui: &mut Ui, pending: &Record) -> Result<Record> {
    let mut ready = Zeroizing::new(*pending);
    ready[..8].copy_from_slice(MAGIC);
    ready[308..].fill(0);
    ready[291] = Wallpaper::DEFAULT.id();
    // A disconnected installation must also work when a cable appears later.
    ready[289] = 1;
    ui.section = tr("VORYAEL  /  FIRST RUN", "VORYAEL  /  PRIMER INICIO");
    let mut stage = 0;
    loop {
        match stage {
            0 => match ui.pick(
                Screen::Welcome.initial(),
                tr("Set up Voryael", "Configurar Voryael"),
                tr(
                    "Create a local account on this computer.",
                    "Cree una cuenta local en este equipo.",
                ),
                &[
                    next(),
                    tr("Accessibility", "Accesibilidad"),
                    tr("Shut down", "Apagar"),
                ],
            ) {
                0 => stage = 1,
                1 => ui.access(),
                2 => crate::acpi::shutdown(ui.touch.take()),
                _ => {}
            },
            1 | 2 => {
                if account(ui, &mut ready, stage - 1)? {
                    stage = if stage == 1 && pending[202] == 2 {
                        2
                    } else {
                        3
                    };
                } else if ui.message.is_empty() && ui.signal("onBackClicked") == [Act("back")] {
                    stage -= 1;
                }
            }
            3 => {
                let Some(host) = ui.ask(
                    Step::Password,
                    tr("Computer name", "Nombre del equipo"),
                    tr(
                        "Use 1–28 letters, digits or internal hyphens.",
                        "Use 1–28 letras, dígitos o guiones internos.",
                    ),
                    false,
                    next(),
                ) else {
                    stage = pending[202] as usize;
                    continue;
                };
                if !(1..=28).contains(&host.len())
                    || host[0] == b'-'
                    || host.last() == Some(&b'-')
                    || !host.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
                {
                    ui.message = tr("Invalid computer name.", "Nombre incorrecto.").into();
                    continue;
                }
                ready[260..289].fill(0);
                ready[260] = host.len() as u8;
                ready[261..261 + host.len()].copy_from_slice(&host);
                stage = 4;
            }
            4 => stage = if appearance(ui, &mut ready) { 5 } else { 3 },
            5 => {
                let network = format!(
                    "Ethernet: {}",
                    if ready[289] == 1 {
                        tr("On", "Sí")
                    } else {
                        tr("Off", "No")
                    }
                );
                let detail = tr(
                    "Keep your account local. Allow automatic Ethernet and DHCP after login? No usage reports are sent.",
                    "Su cuenta es local. ¿Activar Ethernet y DHCP al iniciar sesión? No se envían informes de uso.",
                );
                match ui.pick(
                    Step::Overview,
                    tr("Privacy", "Privacidad"),
                    detail,
                    &[next(), &network, back(), "Wi-Fi"],
                ) {
                    0 => stage = 6,
                    1 => ready[289] ^= 1,
                    3 => super::profiles::wireless(ui, &mut ready),
                    _ => stage = 4,
                }
            }
            _ => {
                if ui.pick(
                    Step::Overview,
                    tr("Ready to start", "Todo listo"),
                    tr(
                        "Save your accounts and open the desktop.",
                        "Guarde sus cuentas y abra el escritorio.",
                    ),
                    &[tr("Start Voryael", "Iniciar Voryael"), back()],
                ) == 0
                {
                    ready[206] = ui.access;
                    return Ok(*ready);
                }
                stage = 5;
            }
        }
    }
}
