use anyhow::Result;
use image::{ImageFormat, ImageReader, Rgba};
use lookout::{Frame, Point};
use std::{io::Cursor, path::Path};

pub(super) fn load(path: &Path) -> Result<Frame> {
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
    let image = if image.width() > 1920 || image.height() > 1080 {
        image.thumbnail(1920, 1080)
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

pub fn mark(frame: Frame, point: &Point, path: &Path) -> Result<()> {
    let mut image = image::load_from_memory(&frame.png)?.into_rgba8();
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
    fn annotation_never_overwrites_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.png");
        image::RgbImage::new(64, 64).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(mark(load(&path).unwrap(), &Point { x: 32, y: 32 }, &path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
