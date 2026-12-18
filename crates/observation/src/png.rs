use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage, ImageEncoder, ImageFormat, ImageReader, Rgb, RgbImage, Rgba,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use lookout::{Frame, Point};
use std::{io::Cursor, path::Path};

pub(super) fn load(path: &Path) -> Result<Frame> {
    Ok(load_original(path)?.0)
}

pub(super) fn load_original(path: &Path) -> Result<(Frame, DynamicImage)> {
    let mut reader = ImageReader::with_format(
        std::io::BufReader::new(std::fs::File::open(path)?),
        ImageFormat::Png,
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?;
    Ok((encode(&image)?, image))
}

fn encode(image: &DynamicImage) -> Result<Frame> {
    let scaled;
    let image = if image.width() > 1920 || image.height() > 1080 {
        scaled = image.thumbnail(1920, 1080);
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
    let image = if image.width() > 1920 || image.height() > 1080 {
        DynamicImage::ImageRgb8(image)
            .thumbnail(1920, 1080)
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

fn encode_fast_rgb(image: &RgbImage) -> Result<Vec<u8>> {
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

fn draw_ring_rgba(image: &mut image::RgbaImage, point: &Point) {
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let d = x.abs_diff(point.x).pow(2) + y.abs_diff(point.y).pow(2);
        if (100..=256).contains(&d) {
            *pixel = if (121..=225).contains(&d) {
                Rgba([255, 32, 64, 255])
            } else {
                Rgba([255, 255, 255, 255])
            };
        }
    }
}

fn draw_ring_rgb(image: &mut RgbImage, point: &Point) {
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let d = x.abs_diff(point.x).pow(2) + y.abs_diff(point.y).pow(2);
        if (100..=256).contains(&d) {
            *pixel = if (121..=225).contains(&d) {
                Rgb([255, 32, 64])
            } else {
                Rgb([255, 255, 255])
            };
        }
    }
}

pub(super) fn marked_preview_rgb(image: &RgbImage, point: &Point) -> Result<String> {
    let frame_width = image.width();
    let frame_height = image.height();
    ensure!(
        point.x < frame_width && point.y < frame_height,
        "Marker does not match the screenshot"
    );
    let width = frame_width.min(560);
    let height = frame_height.min(112);
    let x = point.x.saturating_sub(width / 2).min(frame_width - width);
    let y = point
        .y
        .saturating_sub(height / 2)
        .min(frame_height - height);
    let mut crop = image::imageops::crop_imm(image, x, y, width, height).to_image();
    draw_ring_rgb(
        &mut crop,
        &Point {
            x: point.x - x,
            y: point.y - y,
        },
    );
    Ok(STANDARD.encode(encode_fast_rgb(&crop)?))
}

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
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    image.write_to(&mut file, ImageFormat::Png)?;
    Ok(())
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
