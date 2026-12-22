use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage, ImageEncoder, ImageFormat, ImageReader, Rgb, RgbImage, Rgba,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use lookout::{Frame, Point};
use std::{io::Cursor, os::unix::fs::OpenOptionsExt, path::Path};

const MAX_FRAME_WIDTH: u32 = 1920;
const MAX_FRAME_HEIGHT: u32 = 1080;
const PREVIEW_WIDTH: u32 = 560;
const PREVIEW_HEIGHT: u32 = 112;
const RING_RED: [u8; 3] = [255, 32, 64];
const RING_WHITE: [u8; 3] = [255, 255, 255];

pub fn marked_preview(frame: Frame, point: &Point) -> Result<String> {
    let image = image::load_from_memory(&frame.png)?.into_rgb8();
    ensure!(
        image.width() == frame.width && image.height() == frame.height,
        "Marker does not match the screenshot"
    );
    marked_preview_rgb(&image, point)
}

pub fn mark(frame: Frame, point: &Point, path: &Path) -> Result<()> {
    let mut image = image::load_from_memory(&frame.png)?.into_rgba8();
    draw_ring_rgba(&mut image, point);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    image.write_to(&mut file, ImageFormat::Png)?;
    Ok(())
}

pub(super) fn marked_preview_rgb(image: &RgbImage, point: &Point) -> Result<String> {
    ensure!(
        point.x < image.width() && point.y < image.height(),
        "Marker does not match the screenshot"
    );
    let (mut crop, center) = crop_around(image, point);
    draw_ring_rgb(&mut crop, &center);
    Ok(STANDARD.encode(encode_fast_rgb(&crop)?))
}

pub(super) fn preview_dimensions(frame_width: u32, frame_height: u32) -> (u32, u32) {
    (
        frame_width.min(PREVIEW_WIDTH),
        frame_height.min(PREVIEW_HEIGHT),
    )
}

pub(super) fn marked_preview_crop(mut crop: RgbImage, center: &Point) -> Result<String> {
    draw_ring_rgb(&mut crop, center);
    Ok(STANDARD.encode(encode_fast_rgb(&crop)?))
}

fn crop_around(image: &RgbImage, point: &Point) -> (RgbImage, Point) {
    let (frame_width, frame_height) = image.dimensions();
    let (width, height) = preview_dimensions(frame_width, frame_height);
    let x = point.x.saturating_sub(width / 2).min(frame_width - width);
    let y = point
        .y
        .saturating_sub(height / 2)
        .min(frame_height - height);
    let crop = image::imageops::crop_imm(image, x, y, width, height).to_image();
    let center = Point {
        x: point.x - x,
        y: point.y - y,
    };
    (crop, center)
}

pub(super) fn draw_ring_rgb(image: &mut RgbImage, point: &Point) {
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        if let Some(color) = ring_color(x, y, point) {
            *pixel = Rgb(color);
        }
    }
}

fn draw_ring_rgba(image: &mut image::RgbaImage, point: &Point) {
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        if let Some([red, green, blue]) = ring_color(x, y, point) {
            *pixel = Rgba([red, green, blue, 255]);
        }
    }
}

fn ring_color(x: u32, y: u32, point: &Point) -> Option<[u8; 3]> {
    let distance_squared = x.abs_diff(point.x).pow(2) + y.abs_diff(point.y).pow(2);
    if !(100..=256).contains(&distance_squared) {
        return None;
    }
    if (121..=225).contains(&distance_squared) {
        Some(RING_RED)
    } else {
        Some(RING_WHITE)
    }
}

pub(super) fn load(path: &Path) -> Result<Frame> {
    Ok(load_original(path)?.0)
}

pub(super) fn load_original(path: &Path) -> Result<(Frame, DynamicImage)> {
    let mut reader = ImageReader::with_format(
        std::io::BufReader::new(std::fs::File::open(path)?),
        ImageFormat::Png,
    );
    reader.limits(decode_limits());
    let image = reader.decode()?;
    Ok((encode(&image)?, image))
}

fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits
}

fn encode(image: &DynamicImage) -> Result<Frame> {
    let scaled;
    let image = if exceeds_frame(image.width(), image.height()) {
        scaled = image.thumbnail(MAX_FRAME_WIDTH, MAX_FRAME_HEIGHT);
        &scaled
    } else {
        image
    };
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png)?;
    Ok(Frame {
        png: png.into_inner(),
        width: image.width(),
        height: image.height(),
    })
}

pub(super) fn encode_rgb(image: RgbImage) -> Result<(Frame, RgbImage)> {
    let image = if exceeds_frame(image.width(), image.height()) {
        DynamicImage::ImageRgb8(image)
            .thumbnail(MAX_FRAME_WIDTH, MAX_FRAME_HEIGHT)
            .into_rgb8()
    } else {
        image
    };
    let png = encode_fast_rgb(&image)?;
    let frame = Frame {
        png,
        width: image.width(),
        height: image.height(),
    };
    Ok((frame, image))
}

fn exceeds_frame(width: u32, height: u32) -> bool {
    width > MAX_FRAME_WIDTH || height > MAX_FRAME_HEIGHT
}

pub(super) fn encode_fast_rgb(image: &RgbImage) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    encoder.write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_keeps_the_ring_on_target_at_the_center_and_edges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("generated.png");
        image::RgbImage::new(900, 560).save(&path).unwrap();
        for (x, y, ring_x, ring_y) in [(0, 0, 13, 0), (450, 280, 293, 56), (899, 559, 546, 111)] {
            let encoded = marked_preview(load(&path).unwrap(), &Point { x, y }).unwrap();
            let crop = image::load_from_memory(&STANDARD.decode(encoded).unwrap())
                .unwrap()
                .into_rgba8();
            assert_eq!(crop.dimensions(), (560, 112));
            assert_eq!(crop.get_pixel(ring_x, ring_y).0, [255, 32, 64, 255]);
        }
        assert!(marked_preview(load(&path).unwrap(), &Point { x: 900, y: 1 }).is_err());
    }

    #[test]
    fn keeps_original_dimensions_when_scaling_a_capture() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tall.png");
        image::RgbImage::new(240, 2160).save(&path).unwrap();
        let (frame, original) = load_original(&path).unwrap();
        assert_eq!((original.width(), original.height()), (240, 2160));
        assert_eq!((frame.width, frame.height), (120, 1080));
    }

    #[test]
    fn annotation_never_overwrites_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.png");
        image::RgbImage::new(64, 64).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(mark(load(&path).unwrap(), &Point { x: 32, y: 32 }, &path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
