use crate::{input, sdk};
use alloc::vec;

/// Windows BITMAPINFOHEADER, uncompressed 24-bit BGR. Check the entire
/// extent before allocating a view or sampling a pixel.
struct Bitmap<'a> {
    bytes: &'a [u8],
    width: usize,
    height: usize,
    stride: usize,
    top_down: bool,
}
impl<'a> Bitmap<'a> {
    fn parse(b: &'a [u8]) -> Option<Self> {
        let d = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        if b.len() < 54
            || &b[..2] != b"BM"
            || d(14) != 40
            || b[26..30] != [1, 0, 24, 0]
            || d(30) != 0
        {
            return None;
        }
        let width = usize::try_from(d(18)).ok()?;
        let height = d(22).unsigned_abs() as usize;
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let stride = (width * 3).next_multiple_of(4);
        let start = usize::try_from(d(10)).ok()?;
        if start < 54 {
            return None;
        }
        Some(Self {
            bytes: b.get(start..start + stride * height)?,
            width,
            height,
            stride,
            top_down: d(22) < 0,
        })
    }
    fn pixel(&self, x: usize, y: usize) -> u32 {
        let row = if self.top_down {
            y
        } else {
            self.height - 1 - y
        };
        let i = row * self.stride + x * 3;
        u32::from_le_bytes([self.bytes[i + 2], self.bytes[i + 1], self.bytes[i], 255])
    }
}
#[no_mangle]
pub extern "C" fn photos_main() -> i32 {
    let Ok(bytes) = input(None, 256 * 1024) else {
        return 1;
    };
    let Some(image) = Bitmap::parse(&bytes) else {
        sdk::write(b"Photos: invalid or oversized BMP\n");
        return 1;
    };
    let mut screen = vec![0; 320 * 200];
    let (mut rotation, mut zoom) = (0, 1usize);
    loop {
        let (w, h) = if rotation % 2 == 0 {
            (image.width, image.height)
        } else {
            (image.height, image.width)
        };
        let divisor = w.div_ceil(320).max(h.div_ceil(200));
        for (i, p) in screen.iter_mut().enumerate() {
            let x = (i % 320) as isize - 160;
            let y = (i / 320) as isize - 100;
            let x = (w as isize / 2 + x * divisor as isize / zoom as isize) as usize;
            let y = (h as isize / 2 + y * divisor as isize / zoom as isize) as usize;
            *p = if x >= w || y >= h {
                0xff281912
            } else {
                let (sx, sy) = match rotation {
                    0 => (x, y),
                    1 => (y, image.height - 1 - x),
                    2 => (image.width - 1 - x, image.height - 1 - y),
                    _ => (image.width - 1 - y, x),
                };
                image.pixel(sx, sy)
            }
        }
        if !sdk::present(&screen) {
            return 1;
        }
        match sdk::key() {
            27 | 113 => return 0,
            114 => rotation = (rotation + 1) % 4,
            43 | 61 => zoom = (zoom * 2).min(8),
            45 => zoom = (zoom / 2).max(1),
            _ => (),
        }
    }
}
