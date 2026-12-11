//! Host reference: unchanged Archinstall-ZFS app.slint, static inventory, no disk access.
use slint::platform::{
    self,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter, WindowEvent,
};
use slint::{ComponentHandle, ModelRc, PhysicalSize};
use std::{
    cell::Cell,
    io::{BufWriter, Write},
    path::Path,
    rc::Rc,
    time::Duration,
};
slint::include_modules!();

struct Host {
    window: Rc<MinimalSoftwareWindow>,
    millis: Rc<Cell<u64>>,
}
impl Platform for Host {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.millis.get())
    }
}

fn main() {
    let destination = std::env::args_os().nth(1).expect("output directory");
    let destination = Path::new(&destination);
    std::fs::create_dir_all(destination).unwrap();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let millis = Rc::new(Cell::new(0));
    platform::set_platform(Box::new(Host {
        window: window.clone(),
        millis: millis.clone(),
    }))
    .unwrap();
    let app = App::new().unwrap();
    app.show().unwrap();
    let welcome = app.global::<WelcomeState>();
    welcome.set_net_ok(true);
    welcome.set_uefi_ok(true);
    welcome.set_zfs_ok(true);
    welcome.set_app_version("0.5.1".into());
    let disk = DiskOverviewRow {
        title: "QEMU HARDDISK".into(),
        subtitle: "192 MiB".into(),
        findings: "Blank disk".into(),
        action: "Use entire disk".into(),
        recommended: true,
        segments: ModelRc::from(
            &[DiskSegment {
                fraction: 1.,
                kind: 4,
                label: "Free space".into(),
                ..Default::default()
            }][..],
        ),
        ..Default::default()
    };
    app.global::<StorageState>()
        .set_overview(ModelRc::from(&[disk][..]));
    let install = app.global::<InstallState>();
    install.set_phase(1);
    install.set_total_phases(3);
    install.set_phase_label("Installing packages".into());
    for (width, height) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let scale = if width == 3840 { 2. } else { 1. };
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        window.set_size(PhysicalSize::new(width, height));
        for (name, step, state) in [
            ("welcome", 0, 0),
            ("disk", 1, 0),
            ("target", 1, 0),
            ("system", 3, 0),
            ("review", 6, 0),
            ("progress", 6, 1),
            ("progress-next", 6, 1),
            ("done", 6, 2),
        ] {
            app.global::<WizardState>().invoke_go_to(step);
            install.set_state(state);
            let popup = app.global::<PopupState>();
            popup.set_text_input_title("Select disk".into());
            popup.set_text_input_visible(name == "target");
            millis.set(millis.get() + 250);
            platform::update_timers_and_animations();
            let mut pixels = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
            window.request_redraw();
            assert!(window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels, width as usize);
            }));
            let path = destination.join(format!("{name}-{width}x{height}.ppm"));
            let mut output = BufWriter::new(std::fs::File::create(path).unwrap());
            write!(output, "P6\n{width} {height}\n255\n").unwrap();
            for p in pixels {
                output.write_all(&[p.r, p.g, p.b]).unwrap();
            }
        }
    }
}
