use crate::{DesktopCapture, x11_capture::checked_screen};
use image::{GenericImageView, Pixel, RgbImage};
use x11rb::{
    protocol::xproto::{ConnectionExt, ImageFormat, Screen, Window},
    rust_connection::RustConnection,
};

pub struct ClickPatch {
    size: (u32, u32),
    left: i16,
    top: i16,
    pixels: RgbImage,
}

impl ClickPatch {
    pub fn unchanged(&self, connection: &RustConnection, index: usize) -> bool {
        let Ok(screen) = checked_screen(connection, index) else {
            return false;
        };
        self.size == screen_size(screen)
            && self
                .read_current(connection, screen.root)
                .is_some_and(|data| self.matches(&data))
    }

    fn read_current(&self, connection: &RustConnection, root: Window) -> Option<Vec<u8>> {
        let request = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                root,
                self.left,
                self.top,
                self.pixels.width().try_into().unwrap(),
                self.pixels.height().try_into().unwrap(),
                u32::MAX,
            )
            .ok()?;
        request.reply().ok().map(|reply| reply.data)
    }

    fn matches(&self, data: &[u8]) -> bool {
        data.len() == self.pixels.len() / 3 * 4
            && self
                .pixels
                .pixels()
                .zip(data.as_chunks::<4>().0)
                .all(|(pixel, bgrx)| pixel.0 == [bgrx[2], bgrx[1], bgrx[0]])
    }
}

impl DesktopCapture {
    pub fn click_patch(&self, x: i32, y: i32) -> Option<ClickPatch> {
        let size = self.original_size()?;
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        if x >= size.0 || y >= size.1 {
            return None;
        }
        let left = x.saturating_sub(48);
        let top = y.saturating_sub(24);
        let width = (x + 49).min(size.0) - left;
        let height = (y + 25).min(size.1) - top;
        let pixels = if let Some(frame) = &self.live {
            RgbImage::from_fn(width, height, |i, j| frame.pixel(left + i, top + j))
        } else {
            let image = self.original.get()?;
            RgbImage::from_fn(width, height, |i, j| {
                image.get_pixel(left + i, top + j).to_rgb()
            })
        };
        Some(ClickPatch {
            size,
            left: left.try_into().ok()?,
            top: top.try_into().ok()?,
            pixels,
        })
    }
}

fn screen_size(screen: &Screen) -> (u32, u32) {
    (
        screen.width_in_pixels.into(),
        screen.height_in_pixels.into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_original_pixels_at_the_desktop_edge() {
        let capture = DesktopCapture::default();
        capture
            .original
            .set(image::DynamicImage::new_rgb8(3840, 24))
            .unwrap();
        assert!(capture.click_patch(-1, 0).is_none());
        assert!(capture.click_patch(3840, 0).is_none());
        let target = capture.click_patch(3839, 0).unwrap();
        assert_eq!(target.pixels.dimensions(), (49, 24));
        let mut data = vec![0; 49 * 24 * 4];
        assert!(target.matches(&data));
        data[3] = 100;
        assert!(target.matches(&data));
        data[48 * 4] = 1;
        assert!(!target.matches(&data));
        assert!(!target.matches(&[]));
    }
}
