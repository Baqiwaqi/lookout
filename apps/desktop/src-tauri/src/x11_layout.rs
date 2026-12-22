use crate::click_confirmation::DesktopPoint;
use gtk::{gdk, prelude::*};
use lookout::Point;
use x11rb::{connection::Connection, protocol::randr::ConnectionExt};

#[derive(Clone, PartialEq)]
pub(crate) struct Layout {
    monitors: Vec<gdk::Rectangle>,
    scale: i32,
}

impl Layout {
    pub(crate) fn current() -> Option<Self> {
        let display = gdk::Display::default()?;
        if !display.backend().is_x11()
            || !display.supports_input_shapes()
            || !display.supports_shapes()
        {
            return None;
        }
        let scale = display.monitor(0)?.scale_factor();
        if scale <= 0 {
            return None;
        }
        let mut monitors = Vec::new();
        for index in 0..display.n_monitors() {
            let monitor = display.monitor(index)?;
            if monitor.scale_factor() != scale {
                return None;
            }
            let g = monitor.geometry();
            monitors.push(gdk::Rectangle::new(
                g.x() * scale,
                g.y() * scale,
                g.width() * scale,
                g.height() * scale,
            ));
        }
        if scale > 1
            && let Some(native) = native_monitors()
        {
            monitors = native;
        }
        Some(Self { monitors, scale })
    }

    pub(crate) fn window_bounds(&self, parent: &gtk::ApplicationWindow) -> Option<[f64; 4]> {
        let (width, height) = self.extent()?;
        let width = f64::from(width) / f64::from(self.scale);
        let height = f64::from(height) / f64::from(self.scale);
        let (x, y) = parent.position();
        let (w, h) = parent.size();
        Some([
            f64::from(x) / width,
            f64::from(y) / height,
            f64::from(x + w) / width,
            f64::from(y + h) / height,
        ])
    }

    pub(crate) fn input_point(
        &self,
        size: (u32, u32),
        point: &Point,
        frame_size: (u32, u32),
    ) -> Option<DesktopPoint> {
        if size != self.extent()? {
            return None;
        }
        let x = map_pixel(point.x, frame_size.0, size.0)?;
        let y = map_pixel(point.y, frame_size.1, size.1)?;
        self.monitors
            .iter()
            .any(|m| {
                (m.x()..m.x() + m.width()).contains(&x) && (m.y()..m.y() + m.height()).contains(&y)
            })
            .then_some(DesktopPoint { x, y })
    }

    pub(crate) fn logical(&self, point: DesktopPoint) -> (i32, i32) {
        (point.x / self.scale, point.y / self.scale)
    }

    fn extent(&self) -> Option<(u32, u32)> {
        let width = self.monitors.iter().map(|m| m.x() + m.width()).max()?;
        let height = self.monitors.iter().map(|m| m.y() + m.height()).max()?;
        Some((width.try_into().ok()?, height.try_into().ok()?))
    }
}

fn native_monitors() -> Option<Vec<gdk::Rectangle>> {
    let (connection, index) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(index)?.root;
    let reply = connection
        .randr_get_monitors(root, true)
        .ok()?
        .reply()
        .ok()?;
    Some(
        reply
            .monitors
            .into_iter()
            .map(|m| gdk::Rectangle::new(m.x.into(), m.y.into(), m.width.into(), m.height.into()))
            .collect(),
    )
}

fn map_pixel(point: u32, frame: u32, extent: u32) -> Option<i32> {
    if point >= frame || extent == 0 {
        return None;
    }
    let center = 2 * u64::from(point) + 1;
    i32::try_from(center * u64::from(extent) / (2 * u64::from(frame))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STACKED_SIZE: (u32, u32) = (3840, 3960);
    const FRAME: (u32, u32) = (1047, 1080);

    fn stacked_displays() -> Layout {
        Layout {
            monitors: vec![
                gdk::Rectangle::new(540, 2160, 2880, 1800),
                gdk::Rectangle::new(0, 0, 3840, 2160),
            ],
            scale: 2,
        }
    }

    #[test]
    fn maps_unscaled_pixels_and_rejects_empty_or_out_of_range_points() {
        assert_eq!(map_pixel(42, 640, 640), Some(42));
        assert_eq!(map_pixel(0, 0, 640), None);
        assert_eq!(map_pixel(0, 640, 0), None);
        assert_eq!(map_pixel(640, 640, 640), None);
    }

    #[test]
    fn maps_scaled_input_points_across_stacked_displays_and_rejects_gaps() {
        let layout = stacked_displays();
        let point = Point { x: 523, y: 540 };
        let physical = layout.input_point(STACKED_SIZE, &point, FRAME).unwrap();
        assert_eq!((physical.x, physical.y), (1920, 1981));
        assert!(layout.input_point((1920, 1980), &point, FRAME).is_none());
        assert!(
            layout
                .input_point(STACKED_SIZE, &Point { x: 0, y: 1079 }, FRAME)
                .is_none()
        );
    }

    #[test]
    fn locates_logical_positions_across_stacked_displays_and_rejects_gaps() {
        let layout = stacked_displays();
        let locate = |x, y| {
            layout
                .input_point(STACKED_SIZE, &Point { x, y }, FRAME)
                .map(|p| layout.logical(p))
        };
        assert_eq!(locate(523, 540), Some((960, 990)));
        assert_eq!(locate(523, 1079), Some((960, 1979)));
        assert_eq!(locate(1046, 0), Some((1919, 0)));
        assert_eq!(locate(0, 1079), None);
        assert_eq!(locate(1047, 0), None);
        assert_eq!(
            layout.input_point((2880, 1800), &Point { x: 300, y: 600 }, FRAME),
            None
        );
    }

    fn three_displays() -> Layout {
        Layout {
            monitors: vec![
                gdk::Rectangle::new(3840, 0, 3840, 2160),
                gdk::Rectangle::new(7680, 1297, 2880, 1800),
                gdk::Rectangle::new(0, 0, 3840, 2160),
            ],
            scale: 2,
        }
    }

    #[test]
    fn maps_native_and_overview_targets_with_an_odd_monitor_offset() {
        let layout = three_displays();
        let size = (10560, 3097);
        let native = Point { x: 4681, y: 87 };
        let input = layout.input_point(size, &native, size).unwrap();
        assert_eq!((input.x, input.y), (4681, 87));
        assert_eq!(layout.logical(input), (2340, 43));
        let overview = Point { x: 851, y: 16 };
        let input = layout.input_point(size, &overview, (1920, 563)).unwrap();
        assert_eq!((input.x, input.y), (4683, 90));
        assert!(layout.input_point((10560, 3096), &native, size).is_none());
    }

    #[test]
    fn checks_native_monitor_edges_before_scaling_for_gtk() {
        let layout = three_displays();
        let size = (10560, 3097);
        let locate = |y| {
            layout
                .input_point(size, &Point { x: 9000, y }, size)
                .map(|p| layout.logical(p))
        };
        assert_eq!(locate(1296), None);
        assert_eq!(locate(1297), Some((4500, 648)));
        assert_eq!(locate(3096), Some((4500, 1548)));
        assert_eq!(locate(3097), None);
    }
}
