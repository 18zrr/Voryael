//! Host-side demo entry point for the Voryael UI components.
//!
//! The library itself is `no_std`; this harness exercises the software render
//! target until a kernel framebuffer backend is wired to the crate.

use voryael_ui::VoryaelUIManager;

fn main() {
    let mut ui_manager = VoryaelUIManager::new(1024, 768);
    ui_manager.initialize();
    ui_manager.render();
    let (width, height) = ui_manager.surface().dimensions();
    println!("Voryael UI: rendered {width}x{height} software surface.");
    println!(
        "Voryael UI: taskbar height {}, accent 0x{:06X}.",
        ui_manager.taskbar().height(),
        ui_manager.theme().accent
    );
}
