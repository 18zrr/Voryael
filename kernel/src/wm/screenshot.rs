//! Capture the composited desktop, including the pointer, as lossless RGB QOI.
use super::*;
use alloc::format;
use voryael_storage::FsError;

// QOI's run, index and RGB opcodes suffice for framebuffer pixels. Bound
// growth fallibly: the compositor already owns three full-size surfaces.
fn encode(frame: &[u32], width: usize, height: usize) -> Option<Vec<u8>> {
    let mut image = Vec::new();
    image.try_reserve(14).ok()?;
    image.extend_from_slice(b"qoif");
    image.extend_from_slice(&(width as u32).to_be_bytes());
    image.extend_from_slice(&(height as u32).to_be_bytes());
    image.extend_from_slice(&[3, 0]); // RGB, sRGB
    let mut previous = 0;
    let mut cache = [u32::MAX; 64]; // No opaque RGB pixels in the initial index.
    let mut run = 0u8;
    for &pixel in frame {
        let pixel = pixel & 0x00ff_ffff;
        image.try_reserve(5).ok()?;
        if pixel == previous {
            run += 1;
            if run == 62 {
                image.push(0xc0 | (run - 1));
                run = 0;
            }
            continue;
        }
        if run != 0 {
            image.push(0xc0 | (run - 1));
            run = 0;
        }
        let [_, r, g, b] = pixel.to_be_bytes();
        let index = (3 * usize::from(r) + 5 * usize::from(g) + 7 * usize::from(b) + 11 * 255) % 64;
        if cache[index] == pixel {
            image.push(index as u8);
        } else {
            image.extend_from_slice(&[0xfe, r, g, b]);
            cache[index] = pixel;
        }
        previous = pixel;
    }
    image.try_reserve(9).ok()?;
    if run != 0 { image.push(0xc0 | (run - 1)); }
    image.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    Some(image)
}

/// Save under the first unused screenshot number; never replace a user file.
pub fn capture() {
    if !initialized() || LOGGED_OUT.load(Ordering::Acquire) { return; }
    render();
    let image = {
        let wm = WM.lock();
        if wm.presented.len() != wm.width * wm.height { return; }
        encode(&wm.presented, wm.width, wm.height)
    };
    let Some(image) = image else {
        crate::notifications::post("Screenshot", "Not enough memory to capture the desktop");
        return;
    };
    let result = crate::fs::volume(|fs| {
        let sb = fs.space()?;
        if image.len().div_ceil(sb.block_size) > sb.free_blocks { return Err(FsError::DiskFull); }
        let entries = fs.list("")?;
        for number in 1..=entries.len() + 1 {
            let name = format!("Screenshot-{number:04}.qoi");
            if !entries.iter().any(|(entry, _)| entry == &name) {
                fs.create_with_data(&name, &image)?;
                return Ok(name);
            }
        }
        Err(FsError::DiskFull)
    });
    let message = match result {
        Ok(name) => format!("Saved /{name}"),
        Err(error) => format!("Screenshot not saved: {error}"),
    };
    crate::notifications::post("Screenshot", &message);
}
