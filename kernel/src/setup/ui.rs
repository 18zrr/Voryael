//! Single-window Slint platform. Only the installer BSP calls into Slint;
//! interrupt handlers enqueue input and advance PIT time as on the desktop.
use crate::{diagnostics, display, framebuffer, keyboard, mouse, timer, usb};
use alloc::{boxed::Box, rc::Rc, vec, vec::Vec};
use core::{cell::RefCell, time::Duration};
use slint::platform::{
    self,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter, WindowEvent,
};
use slint::{ComponentHandle, ModelRc, PhysicalSize, Rgb8Pixel, SharedString};
use voryael_install_ui::{
    slint, DiskOverviewRow, DiskSegment, InstallState, Installer, StorageState,
};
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

enum Response {
    Action(i32),
    Text(Zeroizing<Vec<u8>>),
    Cancel,
}

pub(super) struct Ui {
    view: Installer,
    window: Rc<MinimalSoftwareWindow>,
    reply: Rc<RefCell<Option<Response>>>,
    size: (usize, usize),
    pixels: Vec<Rgb8Pixel>,
    frame: Vec<u32>,
    scale: f32,
    cursor: (i32, i32),
    last_progress: u64,
    tab_navigation: bool,
}
fn strings(values: &[&str]) -> ModelRc<SharedString> {
    ModelRc::from(
        values
            .iter()
            .map(|s| SharedString::from(*s))
            .collect::<Vec<_>>()
            .as_slice(),
    )
}
impl Ui {
    pub(super) fn new() -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        platform::set_platform(Box::new(Board(window.clone()))).expect("installer platform");
        let view = Installer::new().expect("installer view");
        let reply = Rc::new(RefCell::new(None));
        let sink = reply.clone();
        view.on_answer(move |s| {
            *sink.borrow_mut() = Some(
                if s.len() <= 64 && s.bytes().all(|c| (32..=126).contains(&c)) {
                    Response::Text(Zeroizing::new(s.as_bytes().to_vec()))
                } else {
                    Response::Cancel
                },
            );
        });
        let sink = reply.clone();
        view.on_action(move |i| *sink.borrow_mut() = Some(Response::Action(i)));
        let sink = reply.clone();
        view.global::<StorageState>()
            .on_rescan(move || *sink.borrow_mut() = Some(Response::Action(1)));
        let sink = reply.clone();
        view.on_cancel(move || *sink.borrow_mut() = Some(Response::Cancel));
        view.set_version(env!("CARGO_PKG_VERSION").into());
        view.set_codename(env!("VORYAEL_CODENAME").into());
        view.set_diagnostics(crate::limine::cmdline() == "installer diagnostics");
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
        } else {
            1.
        };
        view.show().expect("show installer");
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
            last_progress: 0,
            tab_navigation: false,
            pixels: vec![Rgb8Pixel::default(); size.0 * size.1],
            frame: vec![0; size.0 * size.1],
        }
    }
    fn reset(&self) {
        self.reply.borrow_mut().take();
        self.view.set_editing(false);
        self.view.global::<InstallState>().set_state(0);
    }
    fn paint(&mut self) {
        platform::update_timers_and_animations();
        let mut damage = Default::default();
        self.window.draw_if_needed(|r| {
            damage = r.render(&mut self.pixels, self.size.0);
        });
        let pos = mouse::position();
        let mut regions: Vec<_> = damage
            .iter()
            .map(|(p, s)| Rect::new(p.x, p.y, s.width as usize, s.height as usize))
            .collect();
        if regions.is_empty() && pos == self.cursor {
            return;
        }
        regions.push(Rect::new(self.cursor.0, self.cursor.1, 8, 14));
        regions.push(Rect::new(pos.0, pos.1, 8, 14));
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
        for row in 0..14 {
            for col in 0..=row / 2 {
                let (x, y) = (pos.0 as usize + col, pos.1 as usize + row);
                if x < self.size.0 && y < self.size.1 {
                    self.frame[y * self.size.0 + x] = if col == 0 || col == row / 2 {
                        0x161620
                    } else {
                        0xffffff
                    }
                }
            }
        }
        for rect in regions {
            display::present(&self.frame, self.size.0, rect);
        }
    }
    fn events(&mut self, shortcuts: &[keyboard::Key]) -> Option<Response> {
        use keyboard::Key;
        usb::poll();
        keyboard::poll();
        if super::NETWORK.load(super::Relaxed) {
            crate::net::poll();
        }
        while let Some(e) = mouse::take_event() {
            let position =
                slint::LogicalPosition::new(e.x as f32 / self.scale, e.y as f32 / self.scale);
            let button = platform::PointerEventButton::Left;
            let event = match e.kind {
                mouse::EVENT_MOVE => WindowEvent::PointerMoved { position },
                mouse::EVENT_BUTTON_DOWN if e.button == mouse::BUTTON_LEFT => {
                    WindowEvent::PointerPressed { position, button }
                }
                mouse::EVENT_BUTTON_UP if e.button == mouse::BUTTON_LEFT => {
                    WindowEvent::PointerReleased { position, button }
                }
                mouse::EVENT_WHEEL => WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.,
                    delta_y: e.scroll as f32 * 32.,
                },
                _ => continue,
            };
            self.window.dispatch_event(event);
            if self.reply.borrow().is_some() {
                break;
            }
        }
        while self.reply.borrow().is_none() {
            let Some(e) = keyboard::take_event() else {
                break;
            };
            if e.pressed && e.key == Key::Tab {
                self.tab_navigation = true;
            }
            if e.pressed && !e.repeat && !(e.key == Key::Enter && self.tab_navigation) {
                if let Some(i) = shortcuts.iter().position(|k| *k == e.key) {
                    return Some(Response::Action(i as i32));
                }
            }
            let text = match e.key {
                Key::Char(c) => SharedString::from(
                    core::str::from_utf8(core::slice::from_ref(&c)).unwrap_or(""),
                ),
                Key::Enter => platform::Key::Return.into(),
                Key::Tab => platform::Key::Tab.into(),
                Key::Backspace => platform::Key::Backspace.into(),
                Key::Escape => platform::Key::Escape.into(),
                Key::Left => platform::Key::LeftArrow.into(),
                Key::Right => platform::Key::RightArrow.into(),
                Key::Up => platform::Key::UpArrow.into(),
                Key::Down => platform::Key::DownArrow.into(),
                Key::Delete => platform::Key::Delete.into(),
                _ => continue,
            };
            self.window.dispatch_event(if e.pressed {
                WindowEvent::KeyPressed { text }
            } else {
                WindowEvent::KeyReleased { text }
            });
        }
        self.reply.borrow_mut().take()
    }
    fn wait(&mut self, keys: &[keyboard::Key]) -> Response {
        self.tab_navigation = false;
        loop {
            self.paint();
            if let Some(r) = self.events(keys) {
                return r;
            }
            unsafe { core::arch::asm!("hlt") }
        }
    }
    pub(super) fn welcome(&mut self, results: &[&str], keys: &[keyboard::Key]) -> usize {
        self.reset();
        self.view.set_step(0);
        self.view
            .set_checks(strings(&["Installation media", "Boot target", "Network"]));
        self.view.set_results(strings(results));
        diagnostics::serial_puts("Voryael Installer\n");
        match self.wait(keys) {
            Response::Action(i) => i as usize,
            _ => 1,
        }
    }
    pub(super) fn select_disk(
        &mut self,
    ) -> Result<(usize, alloc::string::String, alloc::string::String), &'static str> {
        self.view
            .global::<InstallState>()
            .set_log_messages(Default::default());
        loop {
            let disk = crate::ata::identify();
            let mut rows = Vec::new();
            let mut eligible = false;
            if let Some((count, model, serial)) = &disk {
                eligible = *count == super::SECTORS
                    && !serial.is_empty()
                    && serial.bytes().all(|c| c.is_ascii_graphic());
                let info = crate::fs::inspect_gpt();
                let summary = if !info.is_empty() {
                    info.as_str()
                } else if eligible {
                    "Every sector must pass the blank-disk check before installation."
                } else {
                    "Requires a 192 MiB ATA primary master with a printable serial."
                };
                rows.push(DiskOverviewRow {
                    title: model.as_str().into(),
                    subtitle: alloc::format!("ATA · {} MiB · {}", count / 2048, serial).into(),
                    findings: summary.into(),
                    action: if eligible {
                        "Select disk".into()
                    } else {
                        Default::default()
                    },
                    segments: ModelRc::from(
                        &[DiskSegment {
                            fraction: 1.,
                            label: "ATA primary master".into(),
                            ..Default::default()
                        }][..],
                    ),
                    ..Default::default()
                });
            }
            self.reset();
            self.view.set_step(1);
            self.view
                .global::<StorageState>()
                .set_overview(ModelRc::from(rows.as_slice()));
            self.view.set_detail("Offline installation uses the whole blank disk. Manual partitioning and resizing are unavailable.".into());
            self.view.set_actions(strings(&["Back"]));
            // Footer action zero is reserved for the disk card.
            diagnostics::serial_puts("Disk overview\n");
            let action = self.wait(&[
                keyboard::Key::Enter,
                keyboard::Key::Char(b'r'),
                keyboard::Key::Escape,
            ]);
            match action {
                Response::Action(0) if eligible => return disk.ok_or("Disk disappeared"),
                Response::Action(1) => continue,
                _ => return Err("Target not selected"),
            }
        }
    }
    pub(super) fn menu(
        &mut self,
        title: &str,
        detail: &str,
        labels: &[&str],
        keys: &[keyboard::Key],
    ) -> usize {
        self.reset();
        self.view.set_step(2);
        self.view
            .set_detail(alloc::format!("{title}\n\n{detail}").into());
        self.view.set_actions(strings(labels));
        diagnostics::serial_puts(&alloc::format!("{title}\n"));
        match self.wait(keys) {
            Response::Action(i) => i as usize,
            _ => 0,
        }
    }
    pub(super) fn input(
        &mut self,
        step: i32,
        title: &str,
        hint: &str,
        secret: bool,
        confirm: &str,
    ) -> Result<Zeroizing<Vec<u8>>, &'static str> {
        self.reset();
        self.view.set_step(step);
        self.view.set_actions(strings(&[]));
        self.view.set_heading(title.into());
        self.view.set_detail(hint.into());
        self.view.set_secret(secret);
        self.view.set_confirm_label(confirm.into());
        self.view.set_editing(true);
        diagnostics::serial_puts(&alloc::format!("{title}\n"));
        let reply = self.wait(&[]);
        self.view.set_editing(false);
        // Commit removal before the next field opens. Otherwise Slint may
        // coalesce false/true and reuse the previous field and its contents.
        self.paint();
        match reply {
            Response::Text(v) => Ok(v),
            _ => Err("Cancelled or invalid input"),
        }
    }
    pub(super) fn progress(
        &mut self,
        title: &str,
        done: usize,
        total: usize,
    ) -> Result<(), &'static str> {
        let now = timer::ticks();
        if done != 0 && done != total && now - self.last_progress < 10 {
            return Ok(());
        }
        self.last_progress = now;
        let state = self.view.global::<InstallState>();
        state.set_state(1);
        state.set_phase_label(title.into());
        state.set_phase(done as i32);
        state.set_total_phases(total as i32);
        if done == 0 || done == total {
            use slint::Model;
            let mut messages: Vec<_> = state.get_log_messages().iter().collect();
            messages.push(voryael_install_ui::LogMessage {
                text: title.into(),
                level: 1,
            });
            state.set_log_messages(ModelRc::from(messages.as_slice()));
            diagnostics::serial_puts(&alloc::format!("{title}\n"))
        }
        self.paint();
        if matches!(
            self.events(&[keyboard::Key::Escape]),
            Some(Response::Action(_) | Response::Cancel)
        ) {
            return Err("Installation cancelled before account publication");
        }
        Ok(())
    }
    pub(super) fn finished(&mut self, result: Result<(), &str>) {
        let state = self.view.global::<InstallState>();
        let label = match result {
            Ok(()) => "Installation complete",
            Err(_) => "Installation stopped",
        };
        let message = result
            .err()
            .unwrap_or("Offline payload and account record verified.");
        state.set_state(if result.is_ok() { 2 } else { 3 });
        state.set_shell_notice("Remove the installation media before rebooting.".into());
        state.set_log_messages(ModelRc::from(
            &[voryael_install_ui::LogMessage {
                text: message.into(),
                level: if result.is_ok() { 1 } else { 4 },
            }][..],
        ));
        diagnostics::serial_puts(&alloc::format!("{label}\n{message}\n"));
        let reply = self.wait(&[keyboard::Key::Enter]);
        if result.is_ok() && matches!(reply, Response::Action(2)) {
            crate::acpi::restart();
        }
    }
}
