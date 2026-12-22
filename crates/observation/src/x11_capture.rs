use crate::{png, zoom};
use anyhow::{Context, Result, ensure};
use image::{GenericImageView, RgbImage};
use lookout::{Frame, Point, Zoom};
use std::sync::{Arc, Mutex};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder},
    rust_connection::RustConnection,
};

const INNER_RADIUS: u32 = 10;

#[derive(Clone)]
pub struct X11Frame(Arc<EncodedFrame>);

impl X11Frame {
    pub async fn read() -> Result<Self> {
        tokio::task::spawn_blocking(|| {
            let (connection, index) = x11rb::connect(None)?;
            let (size, data) = read_screen(&connection, index)?;
            Self::from_bgrx(size, data)
        })
        .await?
    }

    pub(super) fn pixel(&self, x: u32, y: u32) -> image::Rgb<u8> {
        let offset = usize::try_from(y * self.0.size.0 + x).unwrap() * 4;
        let pixel = &self.0.bgrx[offset..];
        image::Rgb([pixel[2], pixel[1], pixel[0]])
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

    pub(super) fn target_patch(&self, point: &Point) -> Option<TargetPatch> {
        let rgb = &self.0.rgb;
        let (width, height) = rgb.dimensions();
        rgb.get_pixel_checked(point.x, point.y)?;
        let radius = INNER_RADIUS * width / self.0.size.0;
        let left = point.x.saturating_sub(radius);
        let top = point.y.saturating_sub(radius);
        let right = (point.x + radius + 1).min(width);
        let bottom = (point.y + radius + 1).min(height);
        Some(TargetPatch {
            size: self.original_size(),
            left,
            top,
            pixels: rgb.view(left, top, right - left, bottom - top).to_image(),
        })
    }

    pub(super) fn marked_preview(&self, point: &Point) -> Result<String> {
        png::marked_preview_rgb(&self.0.rgb, point)
    }

    pub(super) fn marked_preview_native(&self, point: &Point) -> Result<String> {
        let (source_w, source_h) = self.0.size;
        ensure!(
            point.x < source_w && point.y < source_h,
            "Marker does not match the screenshot"
        );
        let (width, height) = png::preview_dimensions(source_w, source_h);
        let left = point.x.saturating_sub(width / 2).min(source_w - width);
        let top = point.y.saturating_sub(height / 2).min(source_h - height);
        let crop = RgbImage::from_fn(width, height, |x, y| self.pixel(left + x, top + y));
        let center = Point {
            x: point.x - left,
            y: point.y - top,
        };
        png::marked_preview_crop(crop, &center)
    }

    pub(super) fn zoom(&self, overview: (u32, u32), point: Point) -> Option<Zoom> {
        let area = zoom::region(self.0.size, overview, point)?;
        let crop = RgbImage::from_fn(area.width, area.height, |x, y| {
            self.pixel(area.origin.x + x, area.origin.y + y)
        });
        zoom::finish(crop, self.0.size, area).ok()
    }

    fn from_bgrx(size: (u32, u32), bgrx: Vec<u8>) -> Result<Self> {
        let count = usize::try_from(size.0)? * usize::try_from(size.1)?;
        ensure!(bgrx.len() == count * 4, "Incomplete X11 image");
        let mut rgb = Vec::with_capacity(count * 3);
        for pixel in bgrx.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        let image = RgbImage::from_raw(size.0, size.1, rgb).context("Invalid X11 image")?;
        let (frame, rgb) = png::encode_rgb(image)?;
        Ok(Self(Arc::new(EncodedFrame {
            bgrx,
            size,
            frame,
            rgb,
        })))
    }
}

pub struct TargetPatch {
    size: (u32, u32),
    left: u32,
    top: u32,
    pixels: RgbImage,
}

impl TargetPatch {
    pub fn matches(&self, frame: &X11Frame) -> bool {
        self.size == frame.original_size()
            && self.pixels.enumerate_pixels().all(|(x, y, pixel)| {
                frame.0.rgb.get_pixel_checked(self.left + x, self.top + y) == Some(pixel)
            })
    }
}

#[derive(Default, Clone)]
pub struct X11Capture(Arc<Mutex<CaptureState>>);

impl X11Capture {
    pub async fn read(&self) -> Result<X11Frame> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || state.lock().unwrap().read()).await?
    }
}

struct EncodedFrame {
    bgrx: Vec<u8>,
    size: (u32, u32),
    frame: Frame,
    rgb: RgbImage,
}

struct Session {
    connection: RustConnection,
    index: usize,
}

#[derive(Default)]
struct CaptureState {
    session: Option<Session>,
    last: Option<X11Frame>,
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
        if let Some(frame) = &self.last
            && frame.0.size == size
            && frame.0.bgrx == data
        {
            return Ok(frame.clone());
        }
        let frame = X11Frame::from_bgrx(size, data)?;
        self.last = Some(frame.clone());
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
    let screen = checked_screen(connection, index)?;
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

pub(super) fn checked_screen(
    connection: &RustConnection,
    index: usize,
) -> Result<&x11rb::protocol::xproto::Screen> {
    let setup = connection.setup();
    let screen = &setup.roots[index];
    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|depth| &depth.visuals)
        .find(|visual| visual.visual_id == screen.root_visual)
        .context("Missing X11 visual")?;
    ensure!(
        setup.image_byte_order == ImageOrder::LSB_FIRST
            && screen.root_depth == 24
            && setup
                .pixmap_formats
                .iter()
                .any(|format| format.depth == 24 && format.bits_per_pixel == 32)
            && (visual.red_mask, visual.green_mask, visual.blue_mask) == (0xff0000, 0xff00, 0xff),
        "Unsupported X11 pixel format"
    );
    Ok(screen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};

    #[test]
    fn checks_the_target_without_matching_the_overlay_or_unrelated_changes() {
        let mut data = vec![0; 80 * 80 * 4];
        let frame = X11Frame::from_bgrx((80, 80), data.clone()).unwrap();
        let target = frame.target_patch(&Point { x: 40, y: 40 }).unwrap();
        data[(40 * 80 + 64) * 4] = 255;
        data[0] = 255;
        assert!(target.matches(&X11Frame::from_bgrx((80, 80), data.clone()).unwrap()));
        assert!(!target.matches(&X11Frame::from_bgrx((160, 40), data.clone()).unwrap()));
        data[(40 * 80 + 42) * 4] = 255;
        assert!(!target.matches(&X11Frame::from_bgrx((80, 80), data.clone()).unwrap()));
    }

    #[test]
    fn clips_the_target_at_the_edges_of_scaled_frames() {
        let data = vec![0; 3840 * 24 * 4];
        let frame = X11Frame::from_bgrx((3840, 24), data.clone()).unwrap();
        let target = frame.target_patch(&Point { x: 1919, y: 0 }).unwrap();
        assert_eq!(target.pixels.dimensions(), (6, 6));
        assert!(target.matches(&frame));
        assert!(frame.target_patch(&Point { x: 1920, y: 0 }).is_none());
    }

    #[test]
    fn converts_x11_blue_green_red_padding_to_opaque_rgba() {
        let sample = X11Frame::from_bgrx((2, 1), vec![10, 20, 30, 0, 40, 50, 60, 1]).unwrap();
        let frame = sample.frame();
        let image = image::load_from_memory(&frame.png).unwrap().into_rgba8();
        assert_eq!(image.as_raw(), &[30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn reuses_encoded_frame_until_pixels_or_size_change() {
        let mut state = CaptureState::default();
        let raw = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let first = state.encode_or_reuse((2, 1), raw.clone()).unwrap();
        let second = state.encode_or_reuse((2, 1), raw).unwrap();
        assert!(Arc::ptr_eq(&first.0, &second.0));

        let changed = state
            .encode_or_reuse((2, 1), vec![11, 20, 30, 0, 40, 50, 60, 0])
            .unwrap();
        assert!(!Arc::ptr_eq(&first.0, &changed.0));
    }

    #[test]
    fn crops_the_marked_preview_directly_from_the_frame() {
        let large = X11Frame::from_bgrx((64, 64), vec![0; 64 * 64 * 4]).unwrap();
        let preview = large.marked_preview(&Point { x: 32, y: 32 }).unwrap();
        let crop = image::load_from_memory(&STANDARD.decode(preview).unwrap())
            .unwrap()
            .into_rgba8();
        assert_eq!(crop.dimensions(), (64, 64));
        assert_eq!(crop.get_pixel(45, 32).0, [255, 32, 64, 255]);
    }
}
