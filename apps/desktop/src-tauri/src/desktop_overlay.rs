use crate::x11_layout::Layout;
use gtk::{cairo, gdk, glib, prelude::*};
use std::{cell::OnceCell, f64::consts::TAU, time::Duration};

const SIZE: i32 = 64;

thread_local! {
    static ACTIVE: glib::WeakRef<gtk::Window> = glib::WeakRef::new();
    static RING_SHAPE: OnceCell<Option<cairo::Region>> = const { OnceCell::new() };
}

pub(crate) fn show(
    parent: &gtk::ApplicationWindow,
    layout: Layout,
    (x, y): (i32, i32),
    check: impl Fn() -> bool + 'static,
) {
    if Layout::current().as_ref() != Some(&layout)
        || !parent.is_mapped()
        || covers_target(parent, x, y)
        || !check()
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
    close_when_stale(&popup, check);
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
