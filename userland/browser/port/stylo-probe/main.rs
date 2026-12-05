//! Verify the pinned Servo CSS implementation and its real worker pool on
//! Zenith. The input is a CSS declaration list granted by the launcher.
#![no_main]

mod runtime;

use std::sync::mpsc;
use style::context::QuirksMode;
use style::global_style_data::{STYLE_THREAD_POOL, StyleThreadPool};
use style::properties::parse_style_attribute;
use style::stylesheets::{CssRuleType, UrlExtraData};

#[no_mangle]
extern "C" fn _start() -> ! {
    let mut buffer = [0; 4096];
    let n = unsafe { runtime::call(7, buffer.as_mut_ptr() as usize, buffer.len(), 0) };
    if n < 0 { runtime::exit(1); }
    let css = str::from_utf8(&buffer[..n as usize]).unwrap().to_owned();

    // Include the calling thread and a native Rayon worker. A result from
    // the caller would not exercise the platform's per-thread runtime.
    stylo_static_prefs::set_pref!("layout.threads", 2);
    let mut handles = Default::default();
    StyleThreadPool::get_thread_handles(&mut handles);
    let (sender, receiver) = mpsc::channel();
    let caller = std::thread::current().id();
    STYLE_THREAD_POOL.pool().as_ref().unwrap().spawn(move || {
        let worker = std::thread::current().id();
        assert_ne!(worker, caller);
        assert!(handles.iter().any(|t| t.id() == worker));
        let base = UrlExtraData::from(url::Url::parse("about:blank").unwrap());
        let declarations = parse_style_attribute(&css, &base, None, QuirksMode::NoQuirks, CssRuleType::Style);
        let mut serialized = String::new();
        declarations.to_css(&mut serialized).unwrap();
        sender.send(serialized).unwrap();
    });
    let output = receiver.recv().unwrap();
    StyleThreadPool::shutdown();
    let report = format!("Stylo worker: {output}\n");
    unsafe { runtime::call(2, report.as_ptr() as usize, report.len(), 0); }
    runtime::exit(0)
}
