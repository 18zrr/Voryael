//! Chromium DisplayManager / MultiStepMixin port. Copyright 2020-2025
//! The Chromium Authors. See LICENSES/chromium-oobe.txt. No storage access.
use super::{language as tr, Key, Relaxed, NETWORK};
use crate::{diagnostics, display, framebuffer, keyboard, mouse, timer, ui_art, usb};
use alloc::{boxed::Box, format, rc::Rc, string::String, vec, vec::Vec};
use core::{cell::Cell, time::Duration};
use slint::platform::{
    self,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter, WindowEvent,
};
use slint::{ComponentHandle, ModelRc, PhysicalSize, Rgb8Pixel, SharedString};
use voryael_install_ui::{slint, Installer, Message, Screen, Signal, Step};
use voryael_ui::geometry::Rect;
use zeroize::Zeroizing;

struct Board(Rc<MinimalSoftwareWindow>);
impl Platform for Board {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(timer::ticks() * 10)
    }
}

pub(super) struct Ui {
    view: Installer,
    window: Rc<MinimalSoftwareWindow>,
    reply: Rc<Cell<Option<usize>>>,
    size: (usize, usize),
    pixels: Vec<Rgb8Pixel>,
    frame: Vec<u32>,
    scale: f32,
    cursor: (i32, i32),
    pub(super) touch: Option<crate::touch::Touch>,
    step: Step,
    next_focus: usize,
    pub section: &'static str,
    pub access: u8,
    pub message: String,
    #[cfg(feature = "installer-media")]
    pub log: String,
    #[cfg(feature = "installer-media")]
    last_progress: u64,
    #[cfg(feature = "installer-media")]
    phase: Option<super::deploy::Phase>,
    #[cfg(feature = "installer-media")]
    started: u64,
    #[cfg(feature = "installer-media")]
    last_poll: u64,
    #[cfg(feature = "installer-media")]
    max_gap: u64,
    #[cfg(feature = "installer-media")]
    counters: (u64, u64, u64),
}

pub(super) const BACK: usize = usize::MAX;
pub(super) const REFRESH: usize = usize::MAX - 1;
// i18nDynamic replacement. Keys are derived from the upstream templates;
// product text is local, with no GRIT, account service or network at runtime.
pub(super) fn text(key: Message) -> &'static str {
    use Message::*;
    match key {
        WelcomeScreenGreeting => tr("Welcome to Voryael", "Bienvenido a Voryael"),
        LanguageSectionTitle => tr("Make it yours", "A tu manera"),
        LanguageDropdownLabel => tr("Language", "Idioma"),
        KeyboardDropdownLabel => tr("Keyboard", "Teclado"),
        TimezoneSectionTitle => tr("Region & time", "Región y hora"),
        AccessibilitySectionTitle => tr("Accessibility", "Accesibilidad"),
        HighContrastOption => tr("High contrast", "Alto contraste"),
        LargeCursorOption => tr("Large text & cursor", "Texto y cursor grandes"),
        A11ySettingToggleOptionOn => tr("On", "Sí"),
        A11ySettingToggleOptionOff => tr("Off", "No"),
        NetworkSectionTitle => tr("Network", "Red"),
        OsInstallDialogIntroNextButton => tr("Install Voryael", "Instalar Voryael"),
        OsInstallDialogErrorViewLogs => tr("View logs", "Ver registro"),
        OsInstallDialogErrorNoDestSubtitle => tr(
            "Use primary ATA, ICH9 SATA port 0 or a single NVMe controller with namespace 1.",
            "Use ATA primario, SATA ICH9 puerto 0 o un controlador NVMe con espacio de nombres 1.",
        ),
        OsInstallDialogConfirmTitle => tr("Confirm installation", "Confirmar instalación"),
        OsInstallDialogSuccessTitle => tr("Installation complete", "Instalación completa"),
        OsInstallDialogErrorTitle => tr("Installation stopped", "Instalación detenida"),
        OsInstallDialogInProgressTitle => tr("Installing Voryael", "Instalando Voryael"),
        OsInstallDialogServiceLogsTitle => tr("Service log", "Registro"),
        ThemeSelectionScreenTitle => tr("Personalize", "Personalizar"),
        LocalPasswordSetupSubtitle => tr(
            "Use 4–16 printable ASCII characters.",
            "Use de 4 a 16 caracteres ASCII imprimibles.",
        ),
        _ => unreachable!("Only native catalog keys can reach setup"),
    }
}
impl Ui {
    pub fn new(access: u8) -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        platform::set_platform(Box::new(Board(window.clone()))).expect("OOBE platform");
        let view = Installer::new().expect("OOBE view");
        let reply = Rc::new(Cell::new(None));
        let sink = reply.clone();
        view.on_action(move |i| sink.set(Some(i as usize)));
        view.set_release(
            concat!(
                "v",
                env!("CARGO_PKG_VERSION"),
                "  /  ",
                env!("VORYAEL_CODENAME")
            )
            .into(),
        );
        let size = framebuffer::dimensions();
        assert!(
            size.0 > 0
                && size.0 <= display::MAX_WIDTH
                && size.1 > 0
                && size.1 <= display::MAX_HEIGHT
        );
        mouse::set_bounds(size.0, size.1);
        let scale = if size.0 >= 3840 && size.1 >= 2160 {
            2.
        } else if size.0 >= 2560 && size.1 >= 1440 {
            1.5
        } else {
            1.
        };
        view.show().expect("show OOBE");
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        window.set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
        Self {
            view,
            window,
            reply,
            size,
            scale,
            cursor: mouse::position(),
            touch: if crate::limine::boot_mode() == crate::limine::BootMode::Safe {
                None
            } else {
                crate::touch::Touch::open()
            },
            pixels: vec![Rgb8Pixel::default(); size.0 * size.1],
            frame: vec![0; size.0 * size.1],
            section: "VORYAEL SETUP",
            step: Screen::Welcome.initial(),
            next_focus: 0,
            access,
            message: String::new(),
            #[cfg(feature = "installer-media")]
            log: String::new(),
            #[cfg(feature = "installer-media")]
            phase: None,
            #[cfg(feature = "installer-media")]
            started: 0,
            #[cfg(feature = "installer-media")]
            last_progress: 0,
            #[cfg(feature = "installer-media")]
            last_poll: 0,
            #[cfg(feature = "installer-media")]
            max_gap: 0,
            #[cfg(feature = "installer-media")]
            counters: (0, 0, 0),
        }
    }
    // Keep the native BSP-only damage presenter. Interrupts only enqueue input.
    fn paint(&mut self) {
        platform::update_timers_and_animations();
        let mut damage = Default::default();
        self.window
            .draw_if_needed(|r| damage = r.render(&mut self.pixels, self.size.0));
        let pos = mouse::position();
        let mut regions: Vec<_> = damage
            .iter()
            .map(|(p, s)| Rect::new(p.x, p.y, s.width as usize, s.height as usize))
            .collect();
        if regions.is_empty() && pos == self.cursor {
            return;
        }
        // Restore the largest footprint even when large text was just disabled.
        let large = self.scale > 1. || self.access & 2 != 0;
        regions.push(ui_art::pointer_rect(self.cursor, true));
        regions.push(ui_art::pointer_rect(pos, large));
        self.cursor = pos;
        let bounds = Rect::new(0, 0, self.size.0, self.size.1);
        for area in regions.iter().filter_map(|r| r.intersection(bounds)) {
            for y in area.y as usize..area.bottom() as usize {
                let offset = y * self.size.0 + area.x as usize;
                let span = offset..offset + area.w;
                for (dst, p) in self.frame[span.clone()].iter_mut().zip(&self.pixels[span]) {
                    *dst = u32::from_be_bytes([0, p.r, p.g, p.b]);
                }
            }
        }
        ui_art::draw_pointer(&mut self.frame, self.size.0, pos, large);
        for rect in regions.into_iter().filter_map(|r| r.intersection(bounds)) {
            display::present(&self.frame, self.size.0, rect);
        }
    }
    fn events(&mut self) -> Option<Key> {
        usb::poll();
        keyboard::poll();
        if NETWORK.load(Relaxed) || crate::wifi::enabled() {
            crate::net::poll();
        }
        if let Some((x, y)) = self.touch.as_mut().and_then(|t| t.tap()) {
            let position = slint::LogicalPosition::new(
                x as f32 * self.size.0 as f32 / (32768. * self.scale),
                y as f32 * self.size.1 as f32 / (32768. * self.scale),
            );
            let button = platform::PointerEventButton::Left;
            self.window
                .dispatch_event(WindowEvent::PointerPressed { position, button });
            self.window
                .dispatch_event(WindowEvent::PointerReleased { position, button });
            self.window.dispatch_event(WindowEvent::PointerExited);
            return None;
        }
        while let Some(e) = mouse::take_event() {
            let position =
                slint::LogicalPosition::new(e.x as f32 / self.scale, e.y as f32 / self.scale);
            let button = platform::PointerEventButton::Left;
            self.window.dispatch_event(match e.kind {
                mouse::EVENT_MOVE => WindowEvent::PointerMoved { position },
                mouse::EVENT_BUTTON_DOWN if e.button == mouse::BUTTON_LEFT => {
                    WindowEvent::PointerPressed { position, button }
                }
                mouse::EVENT_BUTTON_UP if e.button == mouse::BUTTON_LEFT => {
                    WindowEvent::PointerReleased { position, button }
                }
                _ => continue,
            });
            if self.reply.get().is_some() {
                return None;
            }
        }
        while let Some(e) = keyboard::take_event() {
            if e.pressed && !e.repeat && !e.alt && !e.ctrl && !e.super_key {
                return Some(e.key);
            }
        }
        None
    }
    pub fn signal(&self, handler: &str) -> &'static [Signal] {
        self.step.dispatch(handler)
    }
    #[cfg(feature = "installer-media")]
    pub fn modal(&mut self, handler: &str, dialog: Signal) -> bool {
        let [effect, Signal::Focus(control)] = self.signal(handler) else {
            return false;
        };
        if *effect != dialog {
            return false;
        }
        self.next_focus = match *control {
            "closeConfirmDialogButton" | "serviceLogsLink" => 1,
            "osInstallIntroNextButton" | "closeServiceLogsDialog" => 0,
            _ => return false,
        };
        true
    }
    #[cfg(feature = "installed-system")]
    pub fn preview(&self, accent: u8, wallpaper: crate::wm::Wallpaper) {
        let mut frame = vec![0; 640 * 320];
        crate::wm::fill_wallpaper(&mut frame, 640, 320, wallpaper);
        let mut image = slint::SharedPixelBuffer::<Rgb8Pixel>::new(640, 320);
        for (dst, pixel) in image.make_mut_slice().iter_mut().zip(frame) {
            let [_, r, g, b] = pixel.to_be_bytes();
            *dst = Rgb8Pixel { r, g, b };
        }
        self.view.set_artwork(slint::Image::from_rgb8(image));
        self.view.set_preview(true);
        self.view.set_accent(slint::Color::from_argb_encoded(
            0xff000000 | crate::wm::ACCENTS[accent as usize],
        ));
    }
    #[cfg(feature = "installer-media")]
    pub fn map(&self, ranges: &[(usize, usize)], total: usize) {
        let colors = [0xaaa6bb, 0x8990a7, 0xb19dff, 0x77dad2, 0x97bfff, 0xffba8c];
        let bars = ranges
            .iter()
            .zip(colors)
            .map(|(&(start, len), rgb)| voryael_install_ui::Partition {
                start: start as f32 / total as f32,
                length: len as f32 / total as f32,
                tint: slint::Color::from_argb_encoded(0xff000000 | rgb),
            })
            .collect::<Vec<_>>();
        self.view.set_partitions(ModelRc::from(bars.as_slice()));
    }
    fn show(&mut self, step: Step, title: &str, detail: &str, labels: &[&str], editing: bool) {
        // onBeforeHide: discard stale callbacks and form state, then
        // onBeforeShow: apply the new step data before restoring focus.
        self.reply.set(None);
        if let Some(touch) = &mut self.touch {
            touch.discard();
        }
        self.view.set_field("".into());
        self.view.set_editing(editing);
        self.view.set_focused(
            core::mem::take(&mut self.next_focus).min(labels.len().saturating_sub(1)) as i32,
        );
        self.view.set_welcome(step == Step::Greeting);
        self.view.set_loading(step.binding().2);
        self.view.set_logs(self.section == "INSTALL LOG");
        self.view.set_progress(-1.);
        self.view.set_message(self.message.as_str().into());
        self.message.clear();
        self.view.set_large(self.access & 2 != 0);
        self.view.set_contrast(self.access & 1 != 0);
        self.view
            .set_reduced(self.access & 4 != 0 || self.size.1 < 670);
        let section = match self.section {
            "VORYAEL INSTALLER" => tr(self.section, "INSTALADOR DE VORYAEL"),
            "INSTALL LOG" => tr(self.section, "REGISTRO DE INSTALACIÓN"),
            _ => self.section,
        };
        self.view.set_section(section.into());
        self.view.set_heading(title.into());
        self.view.set_detail(detail.into());
        self.view.set_actions(ModelRc::from(
            labels
                .iter()
                .map(|s| SharedString::from(*s))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
        self.view.set_help(
            tr(
                "Tab or arrows to move    /    Enter to select    /    Esc to go back",
                "Tab o flechas para navegar    /    Intro para elegir    /    Esc para volver",
            )
            .into(),
        );
        if self.step != step {
            self.view.set_shown(!self.view.get_shown());
        }
        self.step = step;
        diagnostics::serial_puts(&format!(
            "[oobe] {} / {}: {title}\n",
            step.binding().0,
            step.binding().1
        ));
        self.paint();
    }
    fn interact(
        &mut self,
        count: usize,
        mut field: Option<&mut Vec<u8>>,
        secret: bool,
        watch_network: bool,
    ) -> usize {
        let mut focus = self.view.get_focused() as usize;
        let status = || {
            (
                crate::wifi::revision(),
                crate::net::selection().0,
                crate::net::our_ip(),
                crate::net::label(),
            )
        };
        let state = watch_network.then(status);
        let result = loop {
            self.paint();
            let key = self.events();
            if state.is_some_and(|s| s != status()) {
                self.reply.set(None);
                self.next_focus = focus;
                break REFRESH;
            }
            if let Some(i) = self.reply.take().filter(|i| *i < count) {
                break i;
            }
            match key {
                Some(Key::Escape) => break BACK,
                Some(Key::Enter) => break focus,
                Some(Key::Tab | Key::Down | Key::Right) => focus = (focus + 1) % count,
                Some(Key::Up | Key::Left) => focus = (focus + count - 1) % count,
                Some(Key::Char(c @ b'1'..=b'9'))
                    if field.is_none() && usize::from(c - b'1') < count =>
                {
                    break usize::from(c - b'1')
                }
                Some(key) if field.is_some() => {
                    let value = field.as_mut().unwrap();
                    match key {
                        Key::Backspace => {
                            if let Some(last) = value.last_mut() {
                                zeroize::Zeroize::zeroize(last);
                            }
                            value.pop();
                        }
                        Key::Char(c @ 32..=126) if value.len() < 64 => value.push(c),
                        _ => continue,
                    }
                    // The renderer never receives the actual secret.
                    // The destructive modal opens on Back until the user types.
                    focus = 0;
                    let tail = &value[value.len().saturating_sub(26)..];
                    self.view.set_field(if secret {
                        (&"**************************"[..tail.len()]).into()
                    } else {
                        core::str::from_utf8(tail).unwrap_or("").into()
                    });
                }
                _ => crate::task::park(crate::smp::idle::Reason::Input,
                    || keyboard::pending() || mouse::pending()),
            }
            self.view.set_focused(focus as i32);
        };
        self.view.set_field("".into());
        self.view.set_partitions(ModelRc::default());
        self.view.set_preview(false);
        result
    }
    pub fn pick(&mut self, step: Step, title: &str, detail: &str, labels: &[&str]) -> usize {
        self.show(step, title, detail, labels, false);
        self.interact(labels.len(), None, false, false)
    }
    pub fn network_menu(
        &mut self,
        step: Step,
        title: &str,
        detail: &str,
        labels: &[&str],
    ) -> usize {
        self.show(step, title, detail, labels, false);
        self.interact(labels.len(), None, false, true)
    }
    pub fn ask(
        &mut self,
        step: Step,
        title: &str,
        hint: &str,
        secret: bool,
        action: &str,
    ) -> Option<Zeroizing<Vec<u8>>> {
        self.show(step, title, hint, &[action, tr("Back", "Volver")], true);
        let mut value = Zeroizing::new(Vec::new());
        value.try_reserve_exact(64).ok()?;
        let submitted = self.interact(2, Some(&mut value), secret, false) == 0;
        if secret {
            keyboard::flush()
        }
        submitted.then_some(value)
    }
    pub fn access(&mut self) {
        loop {
            let flag = |bit| {
                if self.access & bit != 0 {
                    text(Message::A11ySettingToggleOptionOn)
                } else {
                    text(Message::A11ySettingToggleOptionOff)
                }
            };
            let buttons = [
                format!("{}: {}", text(Message::HighContrastOption), flag(1)),
                format!("{}: {}", text(Message::LargeCursorOption), flag(2)),
                format!("{}: {}", tr("Reduce motion", "Reducir movimiento"), flag(4)),
            ];
            match self.pick(
                Step::Accessibility,
                text(Message::AccessibilitySectionTitle),
                "",
                &[&buttons[0], &buttons[1], &buttons[2], tr("Done", "Listo")],
            ) {
                i @ 0..=2 => self.access ^= 1 << i,
                _ if self.signal("closeAccessibilitySection")
                    == [Signal::Show(Screen::Welcome.initial())] =>
                {
                    break
                }
                _ => {}
            }
        }
    }
    #[cfg(feature = "installed-system")]
    pub fn busy(&mut self, title: &str) {
        self.show(Step::Progress, title, "", &[], false);
        self.view.set_help("".into());
        self.paint();
    }
    #[cfg(feature = "installer-media")]
    pub fn begin_install(&mut self) {
        self.phase = None;
        self.last_poll = timer::monotonic() / 1_000_000;
        self.max_gap = 0;
        let (r, w) = crate::block::sector_counts();
        self.counters = (r, w, crate::block::barriers());
    }

    #[cfg(feature = "installer-media")]
    pub fn end_install(&mut self) {
        let (r, w) = crate::block::sector_counts();
        let barriers = crate::block::barriers();
        let gap = self
            .max_gap
            .max(timer::monotonic() / 1_000_000 - self.last_poll);
        diagnostics::record(format_args!(
            "[install] read={} written={} barriers={} max_poll_gap_ms={}\n",
            r.saturating_sub(self.counters.0) * 512,
            w.saturating_sub(self.counters.1) * 512,
            barriers - self.counters.2,
            gap
        ), false);
    }

    #[cfg(feature = "installer-media")]
    pub fn progress(
        &mut self,
        phase: super::deploy::Phase,
        done: usize,
        total: usize,
    ) -> Result<(), &'static str> {
        let now = timer::monotonic() / 1_000_000;
        use super::deploy::Phase::*;
        let (en, es) = match phase {
            Media => ("Checking installation media", "Verificando el medio"),
            Retry => (
                "Checking interrupted copy",
                "Verificando la copia interrumpida",
            ),
            Scan => ("Checking every sector", "Comprobando todos los sectores"),
            Areas => (
                "Checking installation areas",
                "Comprobando zonas de instalación",
            ),
            Copy => ("Copying offline payload", "Copiando el sistema"),
            Verify => ("Verifying disk", "Verificando el disco"),
            First => (
                "Preparing first ext4 profile",
                "Preparando el primer perfil ext4",
            ),
            Second => (
                "Preparing second ext4 profile",
                "Preparando el segundo perfil ext4",
            ),
            Publish => ("Publishing first run", "Preparando el primer inicio"),
        };
        let title = tr(en, es);
        let changed = Some(phase) != self.phase;
        if changed {
            self.phase = Some(phase);
            self.started = now;
            self.log.try_reserve(title.len() + 1).map_err(|_| "Insufficient memory for installation log")?;
            self.log.push_str(title);
            self.log.push('\n');
            self.section = tr("INSTALLATION", "INSTALACIÓN");
            let cancel = [tr("Cancel", "Cancelar")];
            self.show(
                Step::InProgress,
                text(Message::OsInstallDialogInProgressTitle),
                title,
                if phase.cancellable() { &cancel } else { &[] },
                false,
            );
            diagnostics::record(format_args!("{en}\n"), false);
            self.view.set_help("".into());
        }
        // Service input independently of the more expensive text layout.
        if changed || now - self.last_poll >= 20 || done == total {
            self.max_gap = self.max_gap.max(now - self.last_poll);
            self.last_poll = now;
            let key = self.events();
            if phase.cancellable()
                && (matches!(key, Some(Key::Escape | Key::Enter)) || self.reply.take() == Some(0))
            {
                return Err("Installation cancelled. Retry with the same disk, media, sizes and confirmation.");
            }
            if mouse::position() != self.cursor {
                self.paint();
            }
        }
        if !changed && now - self.last_progress < 100 && (done < total || total == 0) {
            return Ok(());
        }
        self.last_progress = now;
        if total == 0 {
            self.paint();
            return Ok(());
        }
        let elapsed = now - self.started;
        let eta = if elapsed >= 300 && done > 0 && done < total {
            let seconds = (elapsed as u128 * (total - done) as u128).div_ceil(done as u128 * 1000);
            format!(
                "\n{}: ~{}:{:02}",
                tr("Time left in this step", "Tiempo restante de este paso"),
                seconds / 60,
                seconds % 60
            )
        } else {
            String::new()
        };
        let (div, unit) = if total >= 2048 {
            (2048, "MiB")
        } else {
            (2, "KiB")
        };
        let detail = if matches!(phase, First | Second) && done == total {
            format!(
                "{title}\n{}",
                tr("Checking ext4 and journal", "Verificando ext4 y el diario")
            )
        } else {
            format!(
                "{title}\n{}%   /   {} {} {} {unit}{eta}",
                100 * done / total,
                done / div,
                tr("of", "de"),
                total.div_ceil(div)
            )
        };
        self.view.set_detail(detail.as_str().into());
        self.view.set_progress(done as f32 / total as f32);
        self.paint();
        Ok(())
    }
}
impl Drop for Ui {
    fn drop(&mut self) {
        let _ = self.view.hide();
        keyboard::flush();
        mouse::isolate();
    }
}
