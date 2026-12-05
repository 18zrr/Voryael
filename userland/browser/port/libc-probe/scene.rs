//! Submit a WebRender display list and read back pixels from its SWGL framebuffer.
use std::sync::mpsc;
use crate::swgl_surface::Surface;
use webrender::{create_webrender_instance, Transaction, WebRenderOptions};
use webrender_api::{
    units::{DeviceIntSize, LayoutRect, LayoutSize},
    ColorF, CommonItemProperties, DisplayListBuilder, DocumentId, Epoch, FramePublishId,
    FrameReadyParams, PipelineId, PrimitiveFlags, RenderNotifier, RenderReasons, SpaceAndClipInfo,
};

struct FrameReady(mpsc::Sender<()>);

impl RenderNotifier for FrameReady {
    fn clone(&self) -> Box<dyn RenderNotifier> { Box::new(Self(self.0.clone())) }
    fn wake_up(&self, _: bool) {}
    fn new_frame_ready(&self, _: DocumentId, _: FramePublishId, params: &FrameReadyParams) {
        if params.render { let _ = self.0.send(()); }
    }
}

pub fn render(rgb: &[u8]) -> Result<String, String> {
    let &[r, g, b] = rgb else { return Err("expected an RGB color".into()) };
    let size = DeviceIntSize::new(64, 32);
    let surface = Surface::new(1, 1)?;
    surface.resize(size.width as u32, size.height as u32)?;
    surface.prepare();
    let (ready, frame) = mpsc::channel();
    let options = WebRenderOptions { clear_color: ColorF::BLACK, ..Default::default() };
    let (mut renderer, sender) = create_webrender_instance(
        surface.gl(), Box::new(FrameReady(ready)), options, None,
    ).map_err(|e| format!("WebRender initialization failed: {e:?}"))?;
    let mut api = sender.create_api();
    let document = api.add_document(size);
    let pipeline = PipelineId(0, 1);
    let mut list = DisplayListBuilder::new(pipeline);
    list.begin();
    let space = SpaceAndClipInfo::root_scroll(pipeline);
    list.push_simple_stacking_context(space.spatial_id, PrimitiveFlags::default());
    let rect = LayoutRect::from_size(LayoutSize::new(32.0, 16.0));
    let color = ColorF::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0);
    list.push_rect(&CommonItemProperties::new(rect, space), rect, color);
    list.pop_stacking_context();

    let mut txn = Transaction::new();
    txn.set_root_pipeline(pipeline);
    txn.set_display_list(Epoch(1), list.end());
    txn.generate_frame(1, true, false, RenderReasons::TESTING);
    api.send_transaction(document, txn);
    frame.recv().expect("WebRender backend disconnected");
    renderer.update();
    renderer.render(size, 0).expect("WebRender draw failed");
    surface.present();
    let pixels = surface.read_rgba(0, 0, size.width, size.height).ok_or("readback failed")?;
    assert!(surface.read_rgba(1, 0, size.width, 1).is_none());
    assert_eq!(surface.read_rgba(0, 16, 1, 1).as_deref(), Some(&[r, g, b, 255][..]));
    api.shut_down(true);
    renderer.deinit();
    let handle = surface.gl();
    drop(surface);
    assert!(Surface::new(1, 1).is_err());
    drop(handle);
    Surface::new(1, 1)?;
    let mut painted = 0;
    for (i, pixel) in pixels.chunks_exact(4).enumerate() {
        if i % 64 < 32 && i / 64 < 16 {
            if pixel != [r, g, b, 255] { return Err(format!("wrong foreground at {i}: {pixel:?}")); }
            painted += 1;
        } else if pixel != [0, 0, 0, 255] {
            return Err(format!("wrong background at {i}: {pixel:?}"));
        }
    }
    if pixels.len() != 64 * 32 * 4 { return Err("short framebuffer".into()); }
    Ok(format!("WebRender: {painted} pixels #{r:02x}{g:02x}{b:02x} on black\n"))
}
