use crate::png;
use anyhow::{Context, Result, ensure};
use image::RgbImage;
use lookout::{Frame, Point};
use std::sync::{Arc, Mutex};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder},
    rust_connection::RustConnection,
};

struct EncodedFrame {
    size: (u32, u32),
    frame: Frame,
    rgb: RgbImage,
}

#[derive(Clone)]
pub struct X11Frame(Arc<EncodedFrame>);

struct Session {
    connection: RustConnection,
    index: usize,
}

#[derive(Default)]
struct CaptureState {
    session: Option<Session>,
    last: Option<((u32, u32), Vec<u8>, X11Frame)>,
}

#[derive(Default, Clone)]
pub struct X11Capture(Arc<Mutex<CaptureState>>);

impl X11Capture {
    pub async fn read(&self) -> Result<X11Frame> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || state.lock().unwrap().read()).await?
    }
}

impl CaptureState {
    fn read(&mut self) -> Result<X11Frame> {
        let (size, data) = match self.read_raw() {
            Ok(raw) => raw,
            Err(_) => {
                self.session = None;
                self.read_raw()?
            }
        };
        self.encode_or_reuse(size, data)
    }

    fn encode_or_reuse(&mut self, size: (u32, u32), data: Vec<u8>) -> Result<X11Frame> {
        if let Some((last_size, last_data, frame)) = &self.last
            && *last_size == size
            && *last_data == data
        {
            return Ok(frame.clone());
        }
        let frame = X11Frame::from_bgrx(size, &data)?;
        self.last = Some((size, data, frame.clone()));
        Ok(frame)
    }

    fn read_raw(&mut self) -> Result<((u32, u32), Vec<u8>)> {
        let session = match &self.session {
            Some(session) => session,
            None => {
                let (connection, index) = x11rb::connect(None)?;
                self.session.insert(Session { connection, index })
            }
        };
        read_screen(&session.connection, session.index)
    }
}

fn read_screen(connection: &RustConnection, index: usize) -> Result<((u32, u32), Vec<u8>)> {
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
            && (visual.red_mask, visual.green_mask, visual.blue_mask) == (0xff0000, 0xff00, 0xff),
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
    Ok(((width.into(), height.into()), reply.data))
}

impl X11Frame {
    pub async fn read() -> Result<Self> {
        tokio::task::spawn_blocking(|| {
            let (connection, index) = x11rb::connect(None)?;
            let (size, data) = read_screen(&connection, index)?;
            Self::from_bgrx(size, &data)
        })
        .await?
    }

    fn from_bgrx(size: (u32, u32), bgrx: &[u8]) -> Result<Self> {
        let count = usize::try_from(size.0)? * usize::try_from(size.1)?;
        ensure!(bgrx.len() == count * 4, "Incomplete X11 image");
        let mut rgb = Vec::with_capacity(count * 3);
        for pixel in bgrx.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        let image = RgbImage::from_raw(size.0, size.1, rgb).context("Invalid X11 image")?;
        let (frame, rgb) = png::encode_rgb(image)?;
        Ok(Self(Arc::new(EncodedFrame { size, frame, rgb })))
    }

    pub(super) fn original_size(&self) -> (u32, u32) {
        self.0.size
    }

    pub(super) fn frame(&self) -> Frame {
        Frame {
            png: self.0.frame.png.clone(),
            width: self.0.frame.width,
            height: self.0.frame.height,
        }
    }

    pub(super) fn marked_preview(&self, point: &Point) -> Result<String> {
        png::marked_preview_rgb(&self.0.rgb, point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};

    #[test]
    fn converts_x11_blue_green_red_padding_to_opaque_rgba() {
        let sample = X11Frame::from_bgrx((2, 1), &[10, 20, 30, 0, 40, 50, 60, 1]).unwrap();
        let frame = sample.frame();
        let image = image::load_from_memory(&frame.png).unwrap().into_rgba8();
        assert_eq!(image.as_raw(), &[30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn reuses_encoded_frame_until_pixels_or_size_change_and_crops_directly() {
        let mut state = CaptureState::default();
        let raw = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let first = state.encode_or_reuse((2, 1), raw.clone()).unwrap();
        let second = state.encode_or_reuse((2, 1), raw).unwrap();
        assert!(Arc::ptr_eq(&first.0, &second.0));

        let changed = state
            .encode_or_reuse((2, 1), vec![11, 20, 30, 0, 40, 50, 60, 0])
            .unwrap();
        assert!(!Arc::ptr_eq(&first.0, &changed.0));

        let large = X11Frame::from_bgrx((64, 64), &vec![0; 64 * 64 * 4]).unwrap();
        let preview = large.marked_preview(&Point { x: 32, y: 32 }).unwrap();
        let crop = image::load_from_memory(&STANDARD.decode(preview).unwrap())
            .unwrap()
            .into_rgba8();
        assert_eq!(crop.dimensions(), (64, 64));
        assert_eq!(crop.get_pixel(45, 32).0, [255, 32, 64, 255]);
    }
}
