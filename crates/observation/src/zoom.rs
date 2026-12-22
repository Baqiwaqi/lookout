use crate::png;
use anyhow::Result;
use image::{DynamicImage, GenericImageView, Pixel, Rgb, RgbImage};
use lookout::{Frame, Point, Zoom};

const MIN_ZOOM_WIDTH: u32 = 480;
const MIN_ZOOM_HEIGHT: u32 = 320;
const SCALED_ZOOM_WIDTH: u32 = 1200;
const SCALED_ZOOM_HEIGHT: u32 = 768;
const MAX_UNSCALED_WIDTH: u32 = 800;
const MAX_UNSCALED_HEIGHT: u32 = 500;
const GRID_STEP: u32 = 100;
const TICK_STEP: u32 = 50;
const TICK_LEN: u32 = 8;
const DIGIT_SCALE: u32 = 2;
const LABEL_PAD: u32 = 2;
const LABEL_BG: [u8; 3] = [18, 22, 30];
const LABEL_FG: [u8; 3] = [255, 255, 255];

const DIGITS: [[u8; 7]; 10] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
];

pub(super) struct Region {
    pub origin: Point,
    pub guess: Point,
    pub width: u32,
    pub height: u32,
}

pub(super) fn region(source: (u32, u32), overview: (u32, u32), point: Point) -> Option<Region> {
    let (width, height) = crop_size(source, overview)?;
    let sx = map_coord(point.x, overview.0, source.0)?;
    let sy = map_coord(point.y, overview.1, source.1)?;
    let ox = sx.saturating_sub(width / 2).min(source.0 - width);
    let oy = sy.saturating_sub(height / 2).min(source.1 - height);
    Some(Region {
        origin: Point { x: ox, y: oy },
        guess: Point {
            x: sx - ox,
            y: sy - oy,
        },
        width,
        height,
    })
}

pub(super) fn from_dynamic(
    image: &DynamicImage,
    overview: (u32, u32),
    point: Point,
) -> Result<Option<Zoom>> {
    let source = (image.width(), image.height());
    let Some(area) = region(source, overview, point) else {
        return Ok(None);
    };
    let crop = RgbImage::from_fn(area.width, area.height, |x, y| {
        image
            .get_pixel(area.origin.x + x, area.origin.y + y)
            .to_rgb()
    });
    Ok(Some(finish(crop, source, area)?))
}

pub(super) fn finish(mut crop: RgbImage, source: (u32, u32), area: Region) -> Result<Zoom> {
    annotate(&mut crop, &area.guess);
    let png = png::encode_fast_rgb(&crop)?;
    Ok(Zoom {
        frame: Frame {
            png,
            width: area.width,
            height: area.height,
        },
        guess: area.guess,
        origin: area.origin,
        source_width: source.0,
        source_height: source.1,
    })
}

fn crop_size(source: (u32, u32), overview: (u32, u32)) -> Option<(u32, u32)> {
    if source.0 <= MIN_ZOOM_WIDTH && source.1 <= MIN_ZOOM_HEIGHT {
        return None;
    }
    let downscaled = source.0 > overview.0 || source.1 > overview.1;
    let (width, height) = if downscaled {
        (
            source.0.min(SCALED_ZOOM_WIDTH),
            source.1.min(SCALED_ZOOM_HEIGHT),
        )
    } else {
        (
            (source.0 / 3)
                .clamp(MIN_ZOOM_WIDTH, MAX_UNSCALED_WIDTH)
                .min(source.0),
            (source.1 / 3)
                .clamp(MIN_ZOOM_HEIGHT, MAX_UNSCALED_HEIGHT)
                .min(source.1),
        )
    };
    if !downscaled && width == source.0 && height == source.1 {
        return None;
    }
    Some((width, height))
}

fn map_coord(point: u32, from: u32, to: u32) -> Option<u32> {
    if from == 0 || to == 0 || point >= from {
        return None;
    }
    let center = 2 * u128::from(point) + 1;
    let scaled = center * u128::from(to) / (2 * u128::from(from));
    u32::try_from(scaled).ok().map(|value| value.min(to - 1))
}

fn annotate(image: &mut RgbImage, guess: &Point) {
    draw_grid(image);
    draw_ticks(image);
    draw_labels(image);
    png::draw_ring_rgb(image, guess);
}

fn draw_grid(image: &mut RgbImage) {
    let (width, height) = image.dimensions();
    let mut x = GRID_STEP;
    while x < width {
        for y in 0..height {
            blend_contrast(image.get_pixel_mut(x, y), 35);
        }
        x += GRID_STEP;
    }
    let mut y = GRID_STEP;
    while y < height {
        for x in 0..width {
            blend_contrast(image.get_pixel_mut(x, y), 35);
        }
        y += GRID_STEP;
    }
}

fn draw_ticks(image: &mut RgbImage) {
    let (width, height) = image.dimensions();
    let mut x = TICK_STEP;
    while x < width {
        for y in 0..TICK_LEN.min(height) {
            blend_contrast(image.get_pixel_mut(x, y), 70);
        }
        x += TICK_STEP;
    }
    let mut y = TICK_STEP;
    while y < height {
        for x in 0..TICK_LEN.min(width) {
            blend_contrast(image.get_pixel_mut(x, y), 70);
        }
        y += TICK_STEP;
    }
}

fn draw_labels(image: &mut RgbImage) {
    let (width, height) = image.dimensions();
    let mut x = GRID_STEP;
    while x < width {
        draw_number(image, x, x + 4, 4);
        x += GRID_STEP;
    }
    let mut y = GRID_STEP;
    while y < height {
        draw_number(image, y, 4, y + 4);
        y += GRID_STEP;
    }
}

fn draw_number(image: &mut RgbImage, value: u32, x: u32, y: u32) {
    let text = value.to_string();
    let digit_w = 5 * DIGIT_SCALE;
    let digit_h = 7 * DIGIT_SCALE;
    let step = digit_w + DIGIT_SCALE;
    let count = u32::try_from(text.len()).unwrap_or(0);
    let box_w = count * step - DIGIT_SCALE + 2 * LABEL_PAD;
    let box_h = digit_h + 2 * LABEL_PAD;
    let left = x.min(image.width().saturating_sub(box_w));
    let top = y.min(image.height().saturating_sub(box_h));
    fill_rect(image, left, top, box_w, box_h, LABEL_BG);
    for (index, byte) in text.bytes().enumerate() {
        let Some(offset) = u32::try_from(index).ok() else {
            break;
        };
        let digit = usize::from(byte.saturating_sub(b'0')).min(9);
        draw_digit(
            image,
            &DIGITS[digit],
            left + LABEL_PAD + offset * step,
            top + LABEL_PAD,
        );
    }
}

fn draw_digit(image: &mut RgbImage, rows: &[u8; 7], left: u32, top: u32) {
    for (row_index, bits) in rows.iter().enumerate() {
        let Ok(row) = u32::try_from(row_index) else {
            continue;
        };
        for col in 0..5u32 {
            if bits & (1 << (4 - col)) != 0 {
                fill_rect(
                    image,
                    left + col * DIGIT_SCALE,
                    top + row * DIGIT_SCALE,
                    DIGIT_SCALE,
                    DIGIT_SCALE,
                    LABEL_FG,
                );
            }
        }
    }
}

fn fill_rect(image: &mut RgbImage, left: u32, top: u32, width: u32, height: u32, color: [u8; 3]) {
    let right = left.saturating_add(width).min(image.width());
    let bottom = top.saturating_add(height).min(image.height());
    for y in top..bottom {
        for x in left..right {
            *image.get_pixel_mut(x, y) = Rgb(color);
        }
    }
}

fn blend_contrast(pixel: &mut Rgb<u8>, weight: u16) {
    let luma = (u16::from(pixel.0[0]) + u16::from(pixel.0[1]) + u16::from(pixel.0[2])) / 3;
    let accent = if luma < 128 {
        [80u8, 210, 255]
    } else {
        [0u8, 95, 200]
    };
    let keep = 100 - weight;
    for (channel, target) in pixel.0.iter_mut().zip(accent) {
        let mixed = (u16::from(*channel) * keep + u16::from(target) * weight) / 100;
        *channel = u8::try_from(mixed).unwrap_or(255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downscaled_multimonitor_desktop_zooms_to_native_1200_by_768() {
        let area = region((10560, 3097), (1920, 563), Point { x: 960, y: 281 }).unwrap();
        assert_eq!((area.width, area.height), (1200, 768));
        assert_eq!(area.guess, Point { x: 600, y: 384 });
        assert_eq!(area.origin.x + area.guess.x, 5282);
        assert_eq!(area.origin.y + area.guess.y, 1548);
    }

    #[test]
    fn unscaled_desktop_crops_a_centered_window_and_skips_tiny_images() {
        let area = region((1920, 1080), (1920, 1080), Point { x: 20, y: 15 }).unwrap();
        assert_eq!((area.width, area.height), (640, 360));
        assert_eq!(area.origin, Point { x: 0, y: 0 });
        assert_eq!(area.guess, Point { x: 20, y: 15 });
        assert!(region((400, 300), (400, 300), Point { x: 20, y: 20 }).is_none());
    }

    #[test]
    fn zoom_draws_grid_labels_and_ring_without_changing_center_pixel() {
        let image = DynamicImage::new_rgb8(1200, 800);
        let zoom = from_dynamic(&image, (1200, 800), Point { x: 600, y: 400 })
            .unwrap()
            .unwrap();
        assert_eq!((zoom.frame.width, zoom.frame.height), (480, 320));
        let rendered = image::load_from_memory(&zoom.frame.png)
            .unwrap()
            .into_rgb8();
        assert_eq!(rendered.get_pixel(zoom.guess.x, zoom.guess.y).0, [0, 0, 0]);
        assert_eq!(
            rendered.get_pixel(zoom.guess.x + 13, zoom.guess.y).0,
            [255, 32, 64]
        );
        assert_ne!(rendered.get_pixel(100, 150).0, [0, 0, 0]);
    }
}
