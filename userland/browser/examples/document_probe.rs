//! Native parser acceptance probe; its serial output is not a browser window.
#![cfg_attr(target_os = "zenith", no_main)]

use browser::Document;
use std::io::Read;

const LIMIT: usize = 64 * 1024;

#[cfg(target_os = "zenith")]
#[path = "../port/runtime.rs"]
mod runtime;

fn inspect(input: impl Read) -> Result<String, &'static str> {
    let mut bytes = Vec::new();
    input.take(LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|_| "document read failed")?;
    if bytes.len() > LIMIT {
        return Err("document exceeds 64 KiB");
    }
    let document = Document::parse(&bytes);
    Ok(format!("encoding: {}\ntitle: {}\n", document.encoding.name(),
        document.title().as_deref().unwrap_or("(none)")))
}

#[cfg(not(target_os = "zenith"))]
fn main() -> Result<(), &'static str> {
    print!("{}", inspect(std::io::stdin().lock())?);
    Ok(())
}

#[cfg(target_os = "zenith")]
mod guest {
    use super::*;
    #[no_mangle]
    extern "C" fn _start() -> ! {
        let path = std::path::Path::new("/document.html");
        // Servo's file URL conversion requires a rooted path to be absolute.
        assert!(path.is_absolute() && std::path::Path::new("document.html").is_relative());
        let document = std::fs::File::open(path).map_err(|_| "document read failed");
        let (message, code) = match document.and_then(inspect) {
            Ok(report) => (report, 0),
            Err(error) => (format!("{error}\n"), 1),
        };
        for bytes in message.as_bytes().chunks(4096) {
            unsafe { runtime::call(2, bytes.as_ptr() as usize, bytes.len(), 0); }
        }
        runtime::exit(code)
    }
}
