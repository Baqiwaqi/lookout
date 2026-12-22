use crate::desktop_overlay::covers_target;
use gtk::{gdk, prelude::*};
use tauri::Window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Corner {
    right: bool,
    bottom: bool,
}

const CORNERS: [Corner; 4] = [
    Corner {
        right: true,
        bottom: true,
    },
    Corner {
        right: false,
        bottom: true,
    },
    Corner {
        right: true,
        bottom: false,
    },
    Corner {
        right: false,
        bottom: false,
    },
];

pub fn grow_from_nearest_corner(window: &Window) {
    if let Ok(parent) = window.gtk_window()
        && let Some(area) = work_area(&parent)
    {
        let corner = nearest_corner(&area, parent.position(), parent.size());
        parent.set_gravity(gravity(corner));
    }
}

pub(crate) fn dock(parent: &gtk::ApplicationWindow) {
    parent.set_keep_above(true);
    if let Some(area) = work_area(parent) {
        move_to(parent, &area, CORNERS[0]);
    }
}

pub(crate) fn release(parent: &gtk::ApplicationWindow) {
    parent.set_keep_above(false);
}

pub(crate) fn uncover(parent: &gtk::ApplicationWindow, target: (i32, i32)) -> bool {
    if !covers_target(parent, target.0, target.1) {
        return false;
    }
    if let Some(area) = work_area(parent)
        && let Some(corner) = clear_corner(&area, parent.size(), target)
    {
        move_to(parent, &area, corner);
    }
    true
}

fn work_area(parent: &gtk::ApplicationWindow) -> Option<gdk::Rectangle> {
    let window = parent.window()?;
    Some(window.display().monitor_at_window(&window)?.workarea())
}

fn move_to(parent: &gtk::ApplicationWindow, area: &gdk::Rectangle, corner: Corner) {
    let (x, y) = origin(area, parent.size(), corner);
    parent.move_(x, y);
    parent.set_gravity(gravity(corner));
}

fn gravity(corner: Corner) -> gdk::Gravity {
    match (corner.right, corner.bottom) {
        (true, true) => gdk::Gravity::SouthEast,
        (false, true) => gdk::Gravity::SouthWest,
        (true, false) => gdk::Gravity::NorthEast,
        (false, false) => gdk::Gravity::NorthWest,
    }
}

fn origin(area: &gdk::Rectangle, (width, height): (i32, i32), corner: Corner) -> (i32, i32) {
    let x = if corner.right {
        area.width() - width
    } else {
        0
    };
    let y = if corner.bottom {
        area.height() - height
    } else {
        0
    };
    (area.x() + x.max(0), area.y() + y.max(0))
}

fn nearest_corner(
    area: &gdk::Rectangle,
    (x, y): (i32, i32),
    (width, height): (i32, i32),
) -> Corner {
    Corner {
        right: 2 * x + width > 2 * area.x() + area.width(),
        bottom: 2 * y + height > 2 * area.y() + area.height(),
    }
}

fn clear_corner(area: &gdk::Rectangle, size: (i32, i32), (x, y): (i32, i32)) -> Option<Corner> {
    CORNERS.into_iter().find(|&corner| {
        let (left, top) = origin(area, size, corner);
        !((left..left + size.0).contains(&x) && (top..top + size.1).contains(&y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i32, i32) = (600, 260);

    fn laptop() -> gdk::Rectangle {
        gdk::Rectangle::new(3840, 648, 1440, 860)
    }

    #[test]
    fn the_window_docks_inside_its_own_monitor() {
        let origins = CORNERS.map(|corner| origin(&laptop(), SIZE, corner));
        assert_eq!(
            origins,
            [(4680, 1248), (3840, 1248), (4680, 648), (3840, 648)]
        );
        assert_eq!(origin(&laptop(), (1600, 900), CORNERS[0]), (3840, 648));
    }

    #[test]
    fn a_dragged_window_grows_away_from_the_nearest_edges() {
        for corner in CORNERS {
            let position = origin(&laptop(), SIZE, corner);
            assert_eq!(nearest_corner(&laptop(), position, SIZE), corner);
        }
        let centered = (3840 + (1440 - 600) / 2, 648 + (860 - 260) / 2);
        assert_eq!(nearest_corner(&laptop(), centered, SIZE), CORNERS[3]);
    }

    #[test]
    fn a_covered_target_sends_the_window_to_a_corner_that_leaves_it_visible() {
        let corner = |target| clear_corner(&laptop(), SIZE, target);
        assert_eq!(corner((5000, 1300)), Some(CORNERS[1]));
        assert_eq!(corner((4000, 1300)), Some(CORNERS[0]));
        assert_eq!(corner((4500, 700)), Some(CORNERS[0]));
        assert_eq!(clear_corner(&laptop(), (1440, 860), (4500, 700)), None);
    }
}
