use crate::click_confirmation::DesktopPoint;
use gtk::{cairo, gdk, glib, prelude::*};
use lookout::Point;
use std::{cell::OnceCell, f64::consts::TAU, time::Duration};

const SIZE: i32 = 64;

thread_local! {
    static ACTIVE: glib::WeakRef<gtk::Window> = glib::WeakRef::new();
    static RING_SHAPE: OnceCell<Option<cairo::Region>> = const { OnceCell::new() };
}

#[derive(Clone, PartialEq)]
pub(crate) struct Layout {
    monitors: Vec<gdk::Rectangle>,
    scale: i32,
}

impl Layout {
    pub fn current() -> Option<Self> {
        let display = gdk::Display::default()?;
        if !display.backend().is_x11()
            || !display.supports_input_shapes()
            || !display.supports_shapes()
        {
            return None;
        }
        let scale = display.monitor(0)?.scale_factor();
        let mut monitors = Vec::new();
        for index in 0..display.n_monitors() {
            let monitor = display.monitor(index)?;
            if monitor.scale_factor() != scale {
                return None;
            }
            monitors.push(monitor.geometry());
        }
        Some(Self { monitors, scale })
    }

    pub fn window_bounds(&self, parent: &gtk::ApplicationWindow) -> Option<[f64; 4]> {
        let (width, height) = self.extent()?;
        let (width, height) = (f64::from(width), f64::from(height));
        let (x, y) = parent.position();
        let (w, h) = parent.size();
        Some([
            f64::from(x) / width,
            f64::from(y) / height,
            f64::from(x + w) / width,
            f64::from(y + h) / height,
        ])
    }

    pub fn input_point(
        &self,
        size: (u32, u32),
        point: &Point,
        frame_size: (u32, u32),
    ) -> Option<DesktopPoint> {
        if size != self.dimensions()?.1 {
            return None;
        }
        let logical = self.locate(size, point, frame_size)?;
        let x = map_pixel(point.x, frame_size.0, size.0)?;
        let y = map_pixel(point.y, frame_size.1, size.1)?;
        if self.scale <= 0 || (x / self.scale, y / self.scale) != logical {
            return None;
        }
        Some(DesktopPoint { x, y })
    }

    pub fn locate(
        &self,
        size: (u32, u32),
        point: &Point,
        frame_size: (u32, u32),
    ) -> Option<(i32, i32)> {
        let (logical, physical) = self.dimensions()?;
        if size != physical && size != logical {
            return None;
        }
        let x = map_pixel(point.x, frame_size.0, logical.0)?;
        let y = map_pixel(point.y, frame_size.1, logical.1)?;
        self.monitors
            .iter()
            .any(|m| {
                (m.x()..m.x() + m.width()).contains(&x) && (m.y()..m.y() + m.height()).contains(&y)
            })
            .then_some((x, y))
    }

    fn dimensions(&self) -> Option<((u32, u32), (u32, u32))> {
        let (width, height) = self.extent()?;
        let scale = u32::try_from(self.scale).ok()?;
        let logical = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
        let physical = (logical.0.checked_mul(scale)?, logical.1.checked_mul(scale)?);
        Some((logical, physical))
    }

    fn extent(&self) -> Option<(i32, i32)> {
        let width = self.monitors.iter().map(|m| m.x() + m.width()).max()?;
        let height = self.monitors.iter().map(|m| m.y() + m.height()).max()?;
        Some((width, height))
    }
}

pub(crate) fn show(
    parent: &gtk::ApplicationWindow,
    layout: Layout,
    (x, y): (i32, i32),
    check: Option<impl Fn() -> bool + 'static>,
) {
    if Layout::current().as_ref() != Some(&layout)
        || !parent.is_mapped()
        || covers_target(parent, x, y)
        || check.as_ref().is_some_and(|current| !current())
    {
        return;
    }
    let Some(screen) = WidgetExt::screen(parent) else {
        return;
    };
    let Some(shape) = ring_shape() else {
        return;
    };
    dismiss();
    let popup = marker_window(parent, &shape, (x, y));
    ACTIVE.with(|active| active.set(Some(&popup)));
    if let Some(current) = check {
        close_when_stale(&popup, current);
    }
    close_when_covered_or_expired(parent, popup, screen, (x, y));
}

pub(crate) fn covers_target(parent: &gtk::ApplicationWindow, x: i32, y: i32) -> bool {
    let (left, top) = parent.position();
    let (width, height) = parent.size();
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

pub(crate) fn dismiss() {
    ACTIVE.with(|active| {
        if let Some(window) = active.upgrade() {
            active.set(None);
            window.hide();
            window.close();
        }
    });
}

fn map_pixel(point: u32, frame: u32, extent: u32) -> Option<i32> {
    if point >= frame || extent == 0 {
        return None;
    }
    let center = 2 * u64::from(point) + 1;
    i32::try_from(center * u64::from(extent) / (2 * u64::from(frame))).ok()
}

fn ring_shape() -> Option<cairo::Region> {
    RING_SHAPE.with(|cached| {
        cached
            .get_or_init(|| {
                let mask = cairo::ImageSurface::create(cairo::Format::A8, SIZE, SIZE).ok()?;
                cairo::Context::new(&mask).and_then(|ctx| ring(&ctx)).ok()?;
                mask.create_region()
            })
            .clone()
    })
}

fn ring(ctx: &cairo::Context) -> Result<(), cairo::Error> {
    let center = f64::from(SIZE / 2);
    ctx.arc(center, center, 24.0, 0.0, TAU);
    for (width, color) in [
        (9.0, (0.12, 0.06, 0.08)),
        (7.0, (1.0, 1.0, 1.0)),
        (4.0, (1.0, 0.125, 0.25)),
    ] {
        ctx.set_source_rgb(color.0, color.1, color.2);
        ctx.set_line_width(width);
        ctx.stroke_preserve()?;
    }
    Ok(())
}

fn marker_window(
    parent: &gtk::ApplicationWindow,
    shape: &cairo::Region,
    (x, y): (i32, i32),
) -> gtk::Window {
    let popup = gtk::Window::new(gtk::WindowType::Popup);
    popup.set_title("Lookout marker");
    popup.set_transient_for(Some(parent));
    popup.set_destroy_with_parent(true);
    popup.set_focus_on_map(false);
    popup.set_accept_focus(false);
    popup.set_app_paintable(true);
    popup.set_size_request(SIZE, SIZE);
    popup.shape_combine_region(Some(shape));
    popup.input_shape_combine_region(Some(&cairo::Region::create()));
    popup.connect_draw(|_, ctx| {
        let _ = ring(ctx);
        glib::Propagation::Stop
    });
    popup.move_(x - SIZE / 2, y - SIZE / 2);
    popup.show();
    if let Some(display) = gdk::Display::default() {
        display.flush();
    }
    popup
}

fn close_when_stale(popup: &gtk::Window, current: impl Fn() -> bool + 'static) {
    let marker = popup.downgrade();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        let Some(marker) = marker.upgrade().filter(|window| window.is_visible()) else {
            return glib::ControlFlow::Break;
        };
        if !current() {
            marker.close();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn close_when_covered_or_expired(
    parent: &gtk::ApplicationWindow,
    popup: gtk::Window,
    screen: gdk::Screen,
    (x, y): (i32, i32),
) {
    let on_move = parent.connect_configure_event({
        let popup = popup.clone();
        move |parent, _| {
            if popup.is_visible() && covers_target(parent, x, y) {
                popup.close();
            }
            false
        }
    });
    let on_change = screen.connect_monitors_changed({
        let popup = popup.clone();
        move |_| popup.close()
    });
    let parent = parent.downgrade();
    glib::timeout_add_local_once(Duration::from_secs(4), move || {
        if let Some(parent) = parent.upgrade() {
            parent.disconnect(on_move);
        }
        screen.disconnect(on_change);
        if popup.is_visible() {
            popup.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const STACKED_SIZE: (u32, u32) = (3840, 3960);
    const FRAME: (u32, u32) = (1047, 1080);

    fn stacked_displays() -> Layout {
        Layout {
            monitors: vec![
                gdk::Rectangle::new(270, 1080, 1440, 900),
                gdk::Rectangle::new(0, 0, 1920, 1080),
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
        let locate = |x, y| layout.locate(STACKED_SIZE, &Point { x, y }, FRAME);
        assert_eq!(locate(523, 540), Some((960, 990)));
        assert_eq!(locate(523, 1079), Some((960, 1979)));
        assert_eq!(locate(1046, 0), Some((1919, 0)));
        assert_eq!(locate(0, 1079), None);
        assert_eq!(locate(1047, 0), None);
        assert_eq!(
            layout.locate((2880, 1800), &Point { x: 300, y: 600 }, FRAME),
            None
        );
    }
}
