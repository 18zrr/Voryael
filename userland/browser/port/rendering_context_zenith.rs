/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::rc::Rc;

use dpi::PhysicalSize;
use gleam::gl::Gl;
use image::RgbaImage;
use webrender_api::units::DeviceIntRect;

pub use crate::rendering_context_api::RenderingContext;
use crate::swgl_surface::Surface;

pub type Error = &'static str;

/// A single-buffered SWGL context for the native painter. WebViews on the
/// same painter share this context. Pixels are available before present.
pub struct SoftwareRenderingContext(Surface);

impl SoftwareRenderingContext {
    /// Create a surface using the current process's software renderer.
    pub fn new(size: PhysicalSize<u32>) -> Result<Self, Error> {
        Surface::new(size.width, size.height).map(Self)
    }
}

impl RenderingContext for SoftwareRenderingContext {
    fn make_current(&self) -> Result<(), Error> {
        self.0.make_current();
        Ok(())
    }

    fn prepare_for_rendering(&self) {
        self.0.prepare();
    }

    fn size(&self) -> PhysicalSize<u32> {
        let (width, height) = self.0.size();
        PhysicalSize::new(width, height)
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        if let Err(message) = self.0.resize(size.width, size.height) {
            log::warn!("Could not resize software surface to {size:?}: {message}");
        }
    }

    fn present(&self) {
        self.0.present();
    }

    fn gleam_gl_api(&self) -> Rc<dyn Gl> {
        self.0.gl()
    }

    fn read_to_image(&self, rect: DeviceIntRect) -> Option<RgbaImage> {
        let pixels = self.0.read_rgba(rect.min.x, rect.min.y, rect.width(), rect.height())?;
        RgbaImage::from_raw(rect.width() as u32, rect.height() as u32, pixels)
    }
}
