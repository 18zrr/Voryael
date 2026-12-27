//! Native WelcomeScreen, NetworkScreen and OsInstallScreen controllers.
//! Adapted from The Chromium Authors. See LICENSES/chromium-oobe.txt.
use super::ui::text;
use super::{
    deploy::{self, Target},
    keyboard, language as tr,
    ui::Ui,
    Layout, Record, Relaxed, NETWORK, PENDING, SPANISH,
};
use crate::{acpi, net};
use alloc::format;
use voryael_install_ui::Message;
use voryael_install_ui::{
    Screen,
    Signal::{Act, Close, Open, Show},
    Step,
};

fn next() -> &'static str {
    tr("Continue", "Continuar")
}
fn back() -> &'static str {
    tr("Back", "Volver")
}
fn layout_name() -> &'static str {
    if keyboard::COLEMAK.load(Relaxed) {
        "Colemak"
    } else {
        "US QWERTY"
    }
}
fn locale() -> &'static str {
    tr("English", "Español")
}

fn disk_error(error: &'static str) -> &'static str {
    let spanish = match error {
        "Missing or changed disk identity. Rescan the target." => {
            "Identidad de disco no válida. Vuelva a buscar."
        }
        "Supported capacity: 192 MiB to 2 TiB." => "Capacidad admitida: de 192 MiB a 2 TiB.",
        "Existing data or partition table detected. Nothing will be erased." => {
            "Hay datos o particiones. No se borrará nada."
        }
        "Disk contains data; nothing written" => "El disco contiene datos. No se ha escrito nada.",
        "Installation media checksum mismatch" => {
            "El medio de instalación no supera la verificación."
        }
        "hardware entropy unavailable (RDSEED or RDRAND required)" => {
            "Entropía de hardware no disponible. Se requiere RDSEED o RDRAND."
        }
        "Retry needs the original disk, media and partition sizes. Use the same confirmation." => {
            "Use el mismo disco, medio, particiones y confirmación."
        }
        "Disk contains other data. Retry refused."
        | "New data in profile space. Retry refused." => {
            "Hay otros datos en el disco. No se puede reintentar."
        }
        "GPT, bootloader or payload readback failed" => {
            "Error al verificar el sistema, GPT o el gestor de arranque."
        }
        "Installation cancelled. Retry with the same disk, media, sizes and confirmation." => {
            "Instalación cancelada. Use el mismo disco, medio, tamaños y confirmación."
        }
        _ => error,
    };
    tr(error, spanish)
}

fn regional(ui: &mut Ui, settings: &mut Record) {
    loop {
        let labels = [
            format!("UTC {:+}", i16::from(settings[203]) - 12),
            [
                "ISO  /  YYYY-MM-DD",
                tr(
                    "United States  /  MM/DD/YYYY",
                    "Estados Unidos  /  MM/DD/AAAA",
                ),
                tr("Europe  /  DD/MM/YYYY", "Europa  /  DD/MM/AAAA"),
            ][settings[204] as usize]
                .into(),
            tr("Time", "Hora").into(),
        ];
        let time = format!(
            "{}: {}",
            labels[2],
            if settings[205] == 0 { "24 h" } else { "12 h" }
        );
        match ui.pick(
            Step::Timezone,
            text(Message::TimezoneSectionTitle),
            tr(
                "Fixed offset from UTC. Select a row to change it.",
                "Diferencia fija con UTC. Elija una fila para cambiarla.",
            ),
            &[next(), &labels[0], &labels[1], &time, back()],
        ) {
            1 if ui.signal("onTimezoneSelected") == [Act("setTimezoneId")] => {
                if let Some(value) = ui.ask(
                    Step::Timezone,
                    tr("UTC offset", "Diferencia UTC"),
                    tr(
                        "Whole hours from -12 to +14. No daylight saving adjustment.",
                        "Horas de -12 a +14. Sin horario de verano.",
                    ),
                    false,
                    next(),
                ) {
                    match core::str::from_utf8(&value)
                        .ok()
                        .and_then(|v| v.parse::<i16>().ok())
                    {
                        Some(h @ -12..=14) => settings[203] = (h + 12) as u8,
                        _ => ui.message = tr("Invalid offset", "Valor incorrecto").into(),
                    }
                }
            }
            2 => settings[204] = (settings[204] + 1) % 3,
            3 => settings[205] ^= 1,
            _ if ui.signal("closeTimezoneSection") == [Show(Screen::Welcome.initial())] => return,
            _ => {}
        }
    }
}

fn languages(ui: &mut Ui, settings: &mut Record) -> bool {
    loop {
        let lang = format!("{}: {}", text(Message::LanguageDropdownLabel), locale());
        let key = format!(
            "{}: {}",
            text(Message::KeyboardDropdownLabel),
            layout_name()
        );
        let clock = format!(
            "{}: UTC {:+}",
            text(Message::TimezoneSectionTitle),
            i16::from(settings[203]) - 12
        );
        match ui.pick(
            Step::Language,
            text(Message::LanguageSectionTitle),
            "",
            &[
                next(),
                &lang,
                &key,
                tr("Test keyboard", "Probar teclado"),
                &clock,
                back(),
            ],
        ) {
            0 => return true,
            1 if ui.signal("onLanguageSelected") == [Act("setLocaleId")] => {
                SPANISH.fetch_xor(true, Relaxed);
            }
            2 if ui.signal("onKeyboardSelected") == [Act("setInputMethodId")] => {
                keyboard::COLEMAK.fetch_xor(true, Relaxed);
            }
            3 => {
                ui.ask(
                    Step::Language,
                    layout_name(),
                    tr(
                        "Try typing here. Text is discarded.",
                        "Pruebe el teclado. El texto se descarta.",
                    ),
                    false,
                    next(),
                );
            }
            4 if ui.signal("onWelcomeTimezoneButtonClicked") == [Show(Step::Timezone)] => {
                regional(ui, settings)
            }
            _ if ui.signal("closeLanguageSection") == [Show(Screen::Welcome.initial())] => {
                return false
            }
            _ => {}
        }
    }
}

fn network(ui: &mut Ui, settings: &mut Record) -> bool {
    loop {
        let ip = net::our_ip();
        let status = if net::wireless() && ip == [0; 4] {
            format!("Wi-Fi: {} / {}", crate::wifi::summary(), net::label())
        } else if net::wireless() {
            format!("Wi-Fi  /  {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
        } else if net::mac() == [0; 6] {
            tr(
                "No supported Ethernet controller",
                "Sin controlador Ethernet compatible",
            )
            .into()
        } else if !NETWORK.load(Relaxed) {
            tr("Ethernet disabled", "Ethernet desactivado").into()
        } else if !net::link_up() {
            tr("Ethernet cable disconnected", "Cable Ethernet desconectado").into()
        } else if ip == [0; 4] {
            tr(
                "Waiting for DHCP. Check your router and refresh.",
                "Esperando DHCP. Revise el router y actualice.",
            )
            .into()
        } else {
            format!(
                "{}  /  {}.{}.{}.{}",
                net::driver(),
                ip[0],
                ip[1],
                ip[2],
                ip[3]
            )
        };
        let connected = ip != [0; 4] && net::link_up();
        match ui.network_menu(
            Screen::Network.initial(),
            text(Message::NetworkSectionTitle),
            &format!(
                "{status}\n{}",
                tr(
                    "All installation files are on this media.",
                    "Todos los archivos están en este medio."
                )
            ),
            &[
                if connected {
                    next()
                } else {
                    tr("Continue offline", "Continuar sin conexión")
                },
                if NETWORK.load(Relaxed) {
                    tr("Refresh", "Actualizar")
                } else {
                    tr("Connect Ethernet", "Conectar Ethernet")
                },
                "Wi-Fi",
                back(),
                tr(
                    "Disconnect and continue offline",
                    "Desconectar y continuar sin conexión",
                ),
            ][..if net::wired_enabled() || crate::wifi::enabled() {
                5
            } else {
                4
            }],
        ) {
            super::ui::REFRESH => continue,
            choice @ (0 | 4) if ui.signal("onContinue") == [Act("continue")] => {
                let online = choice == 0 && connected;
                if !online {
                    crate::wifi::shutdown();
                    let _ = net::wired(false);
                    NETWORK.store(false, Relaxed);
                }
                settings[207] = online as u8;
                return true;
            }
            1 => {
                if !NETWORK.swap(true, Relaxed) {
                    net::init();
                }
                net::poll();
                if !net::link_up() {
                    ui.message = status;
                }
            }
            2 => super::profiles::wireless(ui, settings),
            _ if ui.signal("onBackClicked") == [Act("back")] => return false,
            _ => {}
        }
    }
}

fn target(ui: &mut Ui) -> Option<Target> {
    let mut index = 0;
    loop {
        let mut list = match Target::scan() {
            Ok(list) => list,
            Err(e) => {
                ui.pick(Step::NoDestinationDeviceFound, tr("Disk scan failed", "Error de búsqueda"), disk_error(e), &[back()]);
                return None;
            }
        };
        if list.is_empty() {
            if ui.pick(
                Step::NoDestinationDeviceFound,
                tr("No destination disk", "Sin disco de destino"),
                text(Message::OsInstallDialogErrorNoDestSubtitle),
                &[tr("Rescan", "Buscar"), back()],
            ) == 0
            {
                continue;
            }
            return None;
        }
        index %= list.len();
        let disk = &list[index];
        let check = disk.inspect();
        let detail = format!(
            "{}   /   {} MiB\n{}   /   {}\n{}",
            disk.model,
            disk.sectors / 2048,
            disk.route,
            disk.serial,
            match check {
                Ok(true) => tr(
                    "Interrupted copy. Use the same sizes and confirmation.",
                    "Copia interrumpida. Repita tamaños y confirmación."
                ),
                Ok(false) => tr(
                    "New disk only. Choose a full or quick check at confirmation.",
                    "Solo discos nuevos. Elija revisión completa o rápida al confirmar."
                ),
                Err(e) => disk_error(e),
            }
        );
        let other = if list.len() > 1 {
            tr("Next disk", "Otro disco")
        } else {
            tr("Rescan", "Buscar")
        };
        match ui.pick(
            Screen::OsInstall.initial(),
            tr("Choose a disk", "Elija un disco"),
            &detail,
            &[
                tr("Select disk", "Seleccionar disco"),
                other,
                tr("Inspect partitions", "Ver particiones"),
                back(),
            ],
        ) {
            0 if check.is_ok() => return Some(list.remove(index)),
            0 => ui.message = tr("Selection refused", "Selección rechazada").into(),
            1 => index += 1,
            2 => inspect(ui),
            _ => return None,
        }
    }
}
fn inspect(ui: &mut Ui) {
    let (text, size, entries) = crate::fs::gpt_report();
    if size > 0 {
        ui.map(&entries, size);
    }
    ui.pick(
        Step::Intro,
        "GPT",
        if text.is_empty() {
            tr("No readable GPT entries", "Sin entradas GPT legibles")
        } else {
            &text
        },
        &[back()],
    );
}
fn plan(ui: &mut Ui, disk: &Target, record: &mut Record) -> bool {
    loop {
        let l = super::account_layout(disk.sectors, record).unwrap();
        let a = l.profile(0).unwrap().1 / 2048;
        let b = l.profile(1).unwrap().1 / 2048;
        ui.map(l.partitions(), disk.sectors);
        let detail=format!("GPT   /   Limine UEFI + BIOS\n{}: {a} MiB   /   {b} MiB {}\nFAT32 ESP: 141 MiB   /   ext4: 16 MiB",
            tr("Private ext4","ext4 privado"),if record[202]==1{tr("reserved","reservado")}else{"ext4"});
        let (dual, size) = match ui.pick(
            Step::Intro,
            tr("Storage layout", "Particiones"),
            &detail,
            &[
                next(),
                tr("Automatic · one account", "Automático · una cuenta"),
                tr("Automatic · two accounts", "Automático · dos cuentas"),
                tr(
                    "Manual · resize second profile",
                    "Manual · tamaño del segundo perfil",
                ),
                back(),
            ],
        ) {
            0 => return true,
            1 => (false, 16),
            2 => (
                true,
                Layout::new(disk.sectors, true)
                    .unwrap()
                    .profile(1)
                    .unwrap()
                    .1
                    / 2048,
            ),
            3 => {
                let Some(value) = ui.ask(
                    Step::Intro,
                    tr("Second profile", "Segundo perfil"),
                    &format!("16 - {} MiB  /  ext4", a + b - 16),
                    false,
                    next(),
                ) else {
                    continue;
                };
                let size = core::str::from_utf8(&value)
                    .ok()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                if Layout::with_second(disk.sectors, size).is_err() {
                    ui.message = tr("Invalid profile size", "Tamaño incorrecto").into();
                    continue;
                }
                (true, size)
            }
            _ => return false,
        };
        record[202] = if dual { 2 } else { 1 };
        record[304..308].copy_from_slice(&(size as u32).to_le_bytes());
    }
}

fn review(ui: &mut Ui, disk: &Target, settings: &mut Record) -> bool {
    loop {
        let Ok(layout) = super::account_layout(disk.sectors, settings) else {
            return false;
        };
        let detail = format!(
            "{}   /   {} MiB\n{}  ·  {}\nGPT · FAT32 · ext4   /   {} + {} MiB\n{} · {} · UTC {:+} · {} · {} h\n{}: {}   /   {}",
            disk.model, disk.sectors / 2048, disk.route, disk.serial,
            layout.profile(0).unwrap().1 / 2048, layout.profile(1).unwrap().1 / 2048,
            locale(), layout_name(), i16::from(settings[203]) - 12,
            ["ISO", "MM/DD", "DD/MM"][settings[204] as usize],
            if settings[205] == 0 { 24 } else { 12 },
            tr("Accounts on first boot","Cuentas al iniciar"), settings[202],
            if settings[207] == 1 { net::label() } else { tr("Offline","Sin red") }
        );
        let detail = if &settings[308..312] == b"VWT1" {
            format!(
                "{detail}\n{}",
                tr(
                    "Encrypted Wi-Fi transfer selected",
                    "Transferencia Wi-Fi cifrada"
                )
            )
        } else {
            detail
        };
        match ui.pick(
            Step::Intro,
            tr("Review installation", "Revisar instalación"),
            &detail,
            &[
                text(Message::OsInstallDialogIntroNextButton),
                tr("Edit partitions", "Editar particiones"),
                tr("Language & time", "Idioma y hora"),
                tr("Network", "Red"),
                back(),
            ],
        ) {
            0 if ui.modal("onIntroNextButtonPressed", Open("osInstallDialogConfirm")) => {
                let Some(token) = ui.ask(
                    Step::Intro,
                    text(Message::OsInstallDialogConfirmTitle),
                    &format!("{} · {} MiB · {} · {}\n{}",
                        disk.model, disk.sectors / 2048, disk.route, disk.serial,
                        tr("This will erase the disk. Type ERASE for a full check.\nFRESH: new blank disks only. Checks installation areas only.\nData elsewhere may be lost. This cannot be undone.",
                           "Se borrará el disco. ERASE: verificación completa.\nFRESH: solo discos nuevos. Revisa solo las zonas de instalación.\nPuede perder otros datos. No se puede deshacer.")),
                    false,
                    tr("Erase and install", "Borrar e instalar"),
                ) else {
                    if !ui.modal(
                        "onCloseConfirmDialogButtonPressed",
                        Close("osInstallDialogConfirm"),
                    ) {
                        return false;
                    }
                    continue;
                };
                if !matches!(token.as_slice(), b"ERASE" | b"FRESH") {
                    ui.message = tr(
                        "Confirmation did not match. Nothing written.",
                        "Confirmación incorrecta. Sin cambios.",
                    )
                    .into();
                    continue;
                }
                if ui.signal("onConfirmNextButtonPressed")
                    != [
                        Close("osInstallDialogConfirm"),
                        Act("os-install-confirm-next"),
                    ]
                {
                    return false;
                }
                settings[200] = keyboard::COLEMAK.load(Relaxed) as u8;
                settings[201] = SPANISH.load(Relaxed) as u8;
                settings[206] = ui.access;
                ui.log.clear();
                ui.begin_install();
                let result = deploy::install(disk, *settings, &token, |phase, n, total| {
                    ui.progress(phase, n, total)
                });
                ui.end_install();
                finished(ui, result);
                return true;
            }
            1 => {
                plan(ui, disk, settings);
            }
            2 => {
                languages(ui, settings);
            }
            3 => {
                network(ui, settings);
            }
            _ => return false,
        }
    }
}
fn finished(ui: &mut Ui, result: super::Result<()>) {
    let (step, title, detail) = match result {
        Ok(()) => (
            Step::Success,
            text(Message::OsInstallDialogSuccessTitle),
            tr(
                "Remove the installation media. Restart to create your local account.",
                "Retire el medio y reinicie para crear su cuenta local.",
            ),
        ),
        Err(e) => {
            crate::diagnostics::record(format_args!("[install] {e}\n"), false);
            let e = disk_error(e);
            if ui.log.try_reserve(e.len()).is_ok() { ui.log.push_str(e); }
            (Step::Failed, text(Message::OsInstallDialogErrorTitle), e)
        }
    };
    loop {
        ui.section = tr("VORYAEL SETUP", "CONFIGURACIÓN DE VORYAEL");
        match ui.pick(
            step,
            title,
            detail,
            &[
                if result.is_ok() {
                    tr("Restart", "Reiniciar")
                } else {
                    back()
                },
                text(Message::OsInstallDialogErrorViewLogs),
                tr("Shut down", "Apagar"),
            ],
        ) {
            0 if result.is_ok() => acpi::restart(ui.touch.take()),
            1 if ui.modal("onServiceLogsLinkClicked", Open("serviceLogsDialog")) => {
                ui.section = "INSTALL LOG";
                let log = core::mem::take(&mut ui.log);
                ui.pick(
                    step,
                    text(Message::OsInstallDialogServiceLogsTitle),
                    &log,
                    &[back()],
                );
                ui.log = log;
                ui.modal("hideServiceLogsDialog", Close("serviceLogsDialog"));
            }
            2 if result.is_ok()
                || ui.signal("onErrorShutdownButtonPressed")
                    == [Act("os-install-error-shutdown")] =>
            {
                acpi::shutdown(ui.touch.take())
            }
            _ if result.is_err() && ui.signal("onBack") == [Act("os-install-exit")] => return,
            _ => {}
        }
    }
}
fn tools(ui: &mut Ui, diagnostics: bool) {
    loop {
        let options = [
            tr("Disks", "Discos"),
            tr("Wi-Fi status", "Estado Wi-Fi"),
            tr("Restart", "Reiniciar"),
            tr("Shut down", "Apagar"),
            tr("Load USB preferences", "Cargar preferencias USB"),
            tr("Save USB preferences", "Guardar preferencias USB"),
        ];
        match ui.pick(
            Step::Intro,
            if diagnostics {
                "Read-only diagnostics"
            } else {
                tr("More options", "Más opciones")
            },
            "",
            &options[..if diagnostics { 4 } else { 6 }],
        ) {
            0 => {
                let list = match Target::scan() {
                    Ok(list) => list,
                    Err(e) => {
                        ui.pick(Step::Intro, tr("Disk scan failed", "Error de búsqueda"), disk_error(e), &[back()]);
                        continue;
                    }
                };
                if list.is_empty() {
                    ui.message = tr("No destination disk", "Sin disco de destino").into();
                }
                for disk in list {
                    match crate::block::select(&disk.route) {
                        Ok(()) => inspect(ui),
                        Err(e) => ui.message = e.into(),
                    }
                }
            }
            1 => {
                let info = crate::wifi::snapshot();
                ui.pick(
                    Step::Default,
                    "Wireless status",
                    &format!(
                        "{}\n{}\n{}",
                        info.adapter,
                        info.ax211_files,
                        crate::wifi::status()
                    ),
                    &[back()],
                );
            }
            2 => acpi::restart(ui.touch.take()),
            3 => acpi::shutdown(ui.touch.take()),
            i @ 4..=5 if !diagnostics => {
                let Some(id) = ui.ask(
                    Step::Intro,
                    "USB preferences",
                    "Dedicated USB profile ID",
                    false,
                    next(),
                ) else {
                    continue;
                };
                let save = (i == 5).then_some((
                    keyboard::COLEMAK.load(Relaxed) as u8 | ((SPANISH.load(Relaxed) as u8) << 1),
                    0,
                ));
                match crate::xhci::preferences(&id, save) {
                    Ok((layout, _)) => {
                        keyboard::COLEMAK.store(layout & 1 != 0, Relaxed);
                        SPANISH.store(layout & 2 != 0, Relaxed);
                        ui.pick(
                            Step::Intro,
                            "USB preferences verified",
                            layout_name(),
                            &[back()],
                        );
                    }
                    Err(e) => ui.message = e.into(),
                }
            }
            _ => return,
        }
    }
}
pub(crate) fn installer() {
    let mut ui = Ui::new(0);
    if crate::limine::cmdline().contains("diagnostics") {
        loop {
            tools(&mut ui, true);
        }
    }
    net::init();
    NETWORK.store(true, Relaxed);
    let mut settings = [0; 512];
    settings[..8].copy_from_slice(PENDING);
    settings[256..260].copy_from_slice(b"SET1");
    settings[203] = 12;
    loop {
        ui.section = "VORYAEL INSTALLER";
        match ui.pick(
            Screen::Welcome.initial(),
            text(Message::WelcomeScreenGreeting),
            "",
            &[
                tr("Install Voryael", "Instalar Voryael"),
                tr("Try Voryael", "Probar Voryael"),
                tr("Accessibility", "Accesibilidad"),
                tr("Language & keyboard", "Idioma y teclado"),
                tr("Power & tools", "Energía y herramientas"),
            ],
        ) {
            0 if ui.signal("onWelcomeNextButtonClicked") == [Act("continue")] => {}
            1 => {
                if ui.pick(
                    Step::Intro,
                    tr("Try Voryael", "Probar Voryael"),
                    tr(
                        "Your files will stay in memory until restart.",
                        "Los archivos se guardan en memoria hasta reiniciar.",
                    ),
                    &[next(), back()],
                ) == 0
                {
                    return;
                }
                continue;
            }
            2 if ui.signal("onWelcomeAccessibilityButtonClicked")
                == [Show(Step::Accessibility)] =>
            {
                ui.access();
                continue;
            }
            3 if ui.signal("onWelcomeSelectLanguageButtonClicked") == [Show(Step::Language)] => {
                languages(&mut ui, &mut settings);
                continue;
            }
            4 => {
                tools(&mut ui, false);
                continue;
            }
            _ => continue,
        }
        'locale: while languages(&mut ui, &mut settings) {
            while network(&mut ui, &mut settings) {
                while let Some(disk) = target(&mut ui) {
                    settings[202] = 1;
                    settings[304..308].copy_from_slice(&16u32.to_le_bytes());
                    while plan(&mut ui, &disk, &mut settings) {
                        if review(&mut ui, &disk, &mut settings) {
                            break 'locale;
                        }
                    }
                }
            }
        }
    }
}
