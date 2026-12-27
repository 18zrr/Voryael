//! Main entry point for the File Manager application.
//!
//! The standalone harness only uses an isolated RAM profile. Explorer uses
//! the active account mount in the graphical kernel.

use filemanager::FileManager;

fn main() {
    let fm = FileManager::new();
    let entries = fm
        .list_directory("/")
        .expect("cannot open temporary profile");
    println!(
        "Voryael File Manager: temporary ext4 profile, {} entries",
        entries.len()
    );
    fm.finish().expect("cannot close temporary profile");
}
