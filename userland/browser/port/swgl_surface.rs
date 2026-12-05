//! Guest-owned single-buffered WebRender surface. Coordinates passed to read_rgba
//! follow Servo's GL (bottom-left) convention; returned rows start at the top.
use gleam::gl::{self, Gl};
use std::{cell::Cell, rc::Rc};

pub struct Surface {
    gl: Rc<swgl::Context<swgl::ContextOwner>>,
    size: Cell<(u32, u32)>,
}

impl Surface {
    pub fn new(width: u32, height: u32) -> Result<Self, &'static str> {
        Self::validate(width, height)?;
        let gl = swgl::Context::try_create_owned().ok_or("software renderer already in use")?;
        let surface = Self { gl: Rc::new(gl), size: Cell::new((0, 0)) };
        surface.resize(width, height)?;
        Ok(surface)
    }

    fn validate(width: u32, height: u32) -> Result<(), &'static str> {
        // Bound both SWGL color/depth allocations before entering C++.
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 4096 * 2160 {
            return Err("unsupported software surface size");
        }
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) { self.size.get() }

    pub fn make_current(&self) { self.gl.make_current(); }

    pub fn resize(&self, width: u32, height: u32) -> Result<(), &'static str> {
        Self::validate(width, height)?;
        if self.size() != (width, height) {
            self.make_current();
            self.gl.init_default_framebuffer(0, 0, width as i32, height as i32, 0, std::ptr::null_mut());
            self.size.set((width, height));
        }
        Ok(())
    }

    pub fn prepare(&self) {
        self.make_current();
        self.gl.bind_framebuffer(gl::FRAMEBUFFER, 0);
    }

    pub fn gl(&self) -> Rc<dyn Gl> { self.gl.clone() }

    pub fn present(&self) {
        self.make_current();
        self.gl.resolve_framebuffer(0);
    }

    pub fn read_rgba(&self, x: i32, y: i32, width: i32, height: i32) -> Option<Vec<u8>> {
        let (w, h) = self.size();
        if x < 0 || y < 0 || width <= 0 || height <= 0 ||
            x.checked_add(width)? > w as i32 || y.checked_add(height)? > h as i32 {
            return None;
        }
        self.prepare();
        self.gl.bind_buffer(gl::PIXEL_PACK_BUFFER, 0);
        let stride = width as usize * 4;
        let mut pixels = vec![0; stride * height as usize];
        self.gl.read_pixels_into_buffer(x, y, width, height, gl::RGBA, gl::UNSIGNED_BYTE, &mut pixels);
        if self.gl.get_error() != gl::NO_ERROR { return None; }
        for row in 0..height as usize / 2 {
            let (top, bottom) = pixels.split_at_mut((height as usize - row - 1) * stride);
            top[row * stride..(row + 1) * stride].swap_with_slice(&mut bottom[..stride]);
        }
        Some(pixels)
    }
}
