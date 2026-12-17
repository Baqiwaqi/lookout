use crate::png;
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use lookout::Frame;
use std::sync::Arc;
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder},
};

#[derive(Clone)]
pub struct X11Frame {
    pub(super) size: (u32, u32),
    pixels: Arc<Vec<u8>>,
}

impl X11Frame {
    pub async fn read() -> Result<Self> {
        tokio::task::spawn_blocking(Self::read_root).await?
    }

    fn read_root() -> Result<Self> {
        let (connection, index) = x11rb::connect(None)?;
        let setup = connection.setup();
        let screen = &setup.roots[index];
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == screen.root_visual)
            .context("Missing X11 visual")?;
        ensure!(
            setup.image_byte_order == ImageOrder::LSB_FIRST
                && screen.root_depth == 24
                && setup
                    .pixmap_formats
                    .iter()
                    .any(|f| f.depth == 24 && f.bits_per_pixel == 32)
                && (visual.red_mask, visual.green_mask, visual.blue_mask)
                    == (0xff0000, 0xff00, 0xff),
            "Unsupported X11 pixel format"
        );
        let width = screen.width_in_pixels;
        let height = screen.height_in_pixels;
        let count = usize::from(width) * usize::from(height);
        ensure!(
            count > 0 && count <= 64 * 1024 * 1024,
            "Invalid desktop size"
        );
        let reply = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                screen.root,
                0,
                0,
                width,
                height,
                u32::MAX,
            )?
            .reply()?;
        ensure!(reply.data.len() == count * 4, "Incomplete X11 image");
        Ok(Self {
            size: (width.into(), height.into()),
            pixels: Arc::new(reply.data),
        })
    }

    pub(super) fn encode(self) -> Result<Frame> {
        let mut pixels = Arc::unwrap_or_clone(self.pixels);
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let image =
            RgbaImage::from_raw(self.size.0, self.size.1, pixels).context("Invalid X11 image")?;
        png::encode(image.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_x11_blue_green_red_padding_to_opaque_rgba() {
        let sample = X11Frame {
            size: (2, 1),
            pixels: Arc::new(vec![10, 20, 30, 0, 40, 50, 60, 1]),
        };
        let frame = sample.encode().unwrap();
        let image = image::load_from_memory(&frame.png).unwrap().into_rgba8();
        assert_eq!(image.as_raw(), &[30, 20, 10, 255, 60, 50, 40, 255]);
    }
}
