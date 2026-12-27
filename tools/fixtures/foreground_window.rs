//! External foreground SDK client for the installed window-grant regression.
#![no_std]

use voryael_sdk as sdk;

const PIXELS: [u32; 320 * 200] = [0xff91_4d32; 320 * 200];

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sdk::exit(1)
}

#[no_mangle]
pub extern "C" fn window_main() -> i32 {
    if sdk::key() != -13 {
        return 2;
    }
    if !sdk::present(&PIXELS) {
        sdk::write(b"window denied\n");
        return 1;
    }
    if sdk::key() != i32::from(b'q') as isize {
        return 1;
    }
    0
}
