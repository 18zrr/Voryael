//! Built-in desktop artwork. Only the selected, embedded JPEG is decoded.
use alloc::vec::Vec;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

// Keep the stored IDs of the default (2) and its successors (0, 1).
// The display order is shared by first run and Settings.
const GALLERY: [(u8, &str, &[u8]); 6] = [
    (2, "Lone Pine", include_bytes!("wallpapers/lone-pine.jpg")),
    (0, "Dunes", include_bytes!("wallpapers/dunes.jpg")),
    (1, "Frost", include_bytes!("wallpapers/frost.jpg")),
    (3, "City Rain", include_bytes!("wallpapers/city-rain.jpg")),
    (4, "Peaks", include_bytes!("wallpapers/peaks.jpg")),
    (5, "Onyx", include_bytes!("wallpapers/onyx.jpg")),
];

/// Validated position in the built-in wallpaper gallery.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Wallpaper(usize);

impl Wallpaper {
    pub(crate) const DEFAULT: Self = Self(0);

    /// Decode the ID shared by account records and desktop preferences.
    pub(crate) fn from_id(id: u8) -> Option<Self> {
        GALLERY.iter().position(|entry| entry.0 == id).map(Self)
    }

    /// Stable on-disk ID, independent of gallery order.
    pub(crate) fn id(self) -> u8 {
        GALLERY[self.0].0
    }

    /// Cycle through the collection in presentation order.
    pub(crate) fn next(self) -> Self {
        Self((self.0 + 1) % GALLERY.len())
    }

    /// Name used by the desktop and the setup preview.
    pub(crate) fn label(self) -> &'static str {
        GALLERY[self.0].1
    }

    /// Render once into the caller's cache or preview, then release the RGB scratch space.
    pub(super) fn render(self, frame: &mut [u32], width: usize, height: usize) -> Option<()> {
        let frame = frame.get_mut(..width.checked_mul(height)?)?;
        if frame.is_empty() {
            return None;
        }
        let options = DecoderOptions::default()
            .set_max_width(2000)
            .set_max_height(1250)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(GALLERY[self.0].2), options);
        decoder.decode_headers().ok()?;
        let (sw, sh) = decoder.dimensions()?;
        let size = decoder.output_buffer_size()?;
        if sw == 0 || sh == 0 || size != sw * sh * 3 {
            return None;
        }
        let mut rgb = Vec::new();
        rgb.try_reserve_exact(size).ok()?;
        rgb.resize(size, 0);
        decoder.decode_into(&mut rgb).ok()?;
        cover(&rgb, sw, sh, frame, width, height);
        Some(())
    }
}

// Use one 16.16 source-pixel step on both axes. Center the viewport in
// the source and clamp the outer half pixel when enlarging the image.
fn cover(rgb: &[u8], sw: usize, sh: usize, dst: &mut [u32], w: usize, h: usize) {
    let step = ((sw << 16) / w).min((sh << 16) / h);
    let start_x = ((sw << 16) - (w - 1) * step) / 2;
    let start_y = ((sh << 16) - (h - 1) * step) / 2;
    for (y, row) in dst.chunks_exact_mut(w).enumerate() {
        let sy = (start_y + y * step).saturating_sub(1 << 15);
        let y0 = sy >> 16;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = ((sy >> 8) & 255) as u32;
        for (x, pixel) in row.iter_mut().enumerate() {
            let sx = (start_x + x * step).saturating_sub(1 << 15);
            let x0 = sx >> 16;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = ((sx >> 8) & 255) as u32;
            let channel = |c: usize| {
                let line = |y: usize| {
                    let a = rgb[3 * (y * sw + x0) + c] as u32;
                    let b = rgb[3 * (y * sw + x1) + c] as u32;
                    a * (256 - fx) + b * fx
                };
                (line(y0) * (256 - fy) + line(y1) * fy + 32768) >> 16
            };
            *pixel = (channel(0) << 16) | (channel(1) << 8) | channel(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_round_trips_and_renders_six_distinct_previews() {
        let mut selected = Wallpaper::DEFAULT;
        let mut previews = Vec::new();
        for id in [2, 0, 1, 3, 4, 5] {
            assert_eq!(selected.id(), id);
            assert_eq!(Wallpaper::from_id(id), Some(selected));
            let mut frame = [u32::MAX; 32 * 18 + 1];
            selected.render(&mut frame, 32, 18).expect(selected.label());
            assert_eq!(frame[32 * 18], u32::MAX);
            assert!(frame[..32 * 18].iter().all(|&p| p <= 0xffffff));
            assert!(!previews.contains(&frame));
            previews.push(frame);
            selected = selected.next();
        }
        assert_eq!(selected, Wallpaper::DEFAULT);
        assert_eq!(Wallpaper::from_id(6), None);
        assert_eq!(Wallpaper::from_id(255), None);
        assert!(selected.render(&mut [0; 3], 2, 2).is_none());
    }

    #[test]
    fn cover_centers_both_crop_axes_and_interpolates_rgb() {
        let strip = [0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0];
        let mut dst = [0; 2];
        cover(&strip, 4, 1, &mut dst, 2, 1);
        assert_eq!(dst, [0xff0000, 0x0000ff]);
        cover(&strip, 1, 4, &mut dst, 1, 2);
        assert_eq!(dst, [0xff0000, 0x0000ff]);
        cover(&strip, 4, 1, &mut dst[..1], 1, 1);
        assert_eq!(dst[0], 0x800080);
        let mut zoom = [0; 9];
        cover(&strip, 2, 2, &mut zoom, 3, 3);
        assert_eq!(
            [zoom[0], zoom[2], zoom[6], zoom[8]],
            [0, 0xff0000, 0x0000ff, 0]
        );
    }
}
