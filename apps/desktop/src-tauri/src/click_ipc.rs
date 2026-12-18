use crate::{
    click_confirmation::{ClickConfirmation, ConfirmError, ProposalId},
    conversation::Highlight,
    desktop_overlay::{self, Layout},
    live_screen::LiveScreen,
    x11_click::X11Click,
};
use gtk::{gdk, gdk_pixbuf::PixbufLoader, glib, prelude::*};
use lookout_observation::DesktopCapture;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, Window};

const LIFETIME: Duration = Duration::from_secs(30);
const STALE: &str = "Target changed or expired. Ask again.";
const FAILED: &str = "Could not verify the click. Check the target.";

#[derive(Default)]
pub struct Clicks(Arc<Mutex<Slot>>);

#[derive(Default)]
struct Slot {
    turn: Option<u32>,
    review: Option<Review>,
}

struct Review {
    target: Target,
    preview: String,
    expires: Instant,
}

impl Clicks {
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Slot::default();
    }

    pub(crate) fn begin(&self, turn: u32) {
        *self.0.lock().unwrap() = Slot {
            turn: Some(turn),
            review: None,
        };
    }

    pub(crate) fn offer(&self, turn: u32, target: Target, preview: &str) -> Option<String> {
        let id = target.id;
        let mut slot = self.0.lock().unwrap();
        if slot.turn != Some(turn) {
            return None;
        }
        slot.review = Some(Review {
            target,
            preview: preview.to_owned(),
            expires: Instant::now() + LIFETIME,
        });
        let state = self.0.clone();
        glib::timeout_add_once(LIFETIME, move || {
            state
                .lock()
                .unwrap()
                .review
                .take_if(|review| review.target.id == id);
        });
        Some(id.token())
    }
}

pub(crate) struct Target {
    id: ProposalId,
    confirmation: ClickConfirmation,
    executor: X11Click,
    layout: Layout,
    position: (i32, i32),
    live: Option<(u32, bool)>,
}

impl Target {
    pub(crate) fn prepare(
        layout: &Layout,
        capture: &DesktopCapture,
        highlight: &Highlight,
        live: Option<(u32, bool)>,
    ) -> Option<Self> {
        let size = capture.original_size()?;
        let point = layout.input_point(size, &highlight.point, highlight.frame_size())?;
        let position = layout.locate(size, &highlight.point, highlight.frame_size())?;
        let patch = capture.click_patch(point.x, point.y)?;
        let executor = X11Click::open(patch)?;
        let control = executor.identify(point)?;
        let mut confirmation = ClickConfirmation::default();
        let id = confirmation.propose(control, point).ok()?;
        Some(Self {
            id,
            confirmation,
            executor,
            layout: layout.clone(),
            position,
            live,
        })
    }
}

impl Review {
    fn valid(&self, window: &Window, parent: &gtk::ApplicationWindow) -> bool {
        let now = Instant::now();
        now < self.expires
            && parent.is_mapped()
            && Layout::current().as_ref() == Some(&self.target.layout)
            && !desktop_overlay::covers_target(
                parent,
                self.target.position.0,
                self.target.position.1,
            )
            && self.target.live.is_none_or(|(id, local)| {
                window
                    .state::<LiveScreen>()
                    .latest(id, now, local)
                    .is_some()
            })
    }

    fn approve(&self, parent: &gtk::ApplicationWindow) -> Result<bool, &'static str> {
        let loader = PixbufLoader::with_type("png").map_err(|_| FAILED)?;
        loader
            .write(&glib::base64_decode(&self.preview))
            .map_err(|_| FAILED)?;
        loader.close().map_err(|_| FAILED)?;
        let pixels = loader.pixbuf().ok_or(FAILED)?;
        let dialog = gtk::MessageDialog::new(
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            gtk::MessageType::Question,
            gtk::ButtonsType::None,
            "Click the marked spot once?",
        );
        dialog.format_secondary_text(Some("Lookout will recheck this area locally, move the pointer and left-click once. Cancel if the red ring is in the wrong place."));
        let image = gtk::Image::from_pixbuf(Some(&pixels));
        dialog.content_area().pack_start(&image, false, false, 10);
        image.show();
        dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        dialog.add_button("Click once", gtk::ResponseType::Accept);
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let accepted = dialog.run() == gtk::ResponseType::Accept && dialog.has_toplevel_focus();
        dialog.close();
        if let Some(display) = gdk::Display::default() {
            display.sync();
        }
        Ok(accepted)
    }
}

#[tauri::command]
pub fn review_click(window: Window, id: String) -> Result<bool, &'static str> {
    if !window.is_focused().unwrap_or(false) {
        return Err(STALE);
    }
    let clicks = window.state::<Clicks>();
    let (turn, mut review) = {
        let mut slot = clicks.0.lock().unwrap();
        (
            slot.turn.ok_or(STALE)?,
            slot.review
                .take_if(|review| review.target.id.token() == id)
                .ok_or(STALE)?,
        )
    };
    desktop_overlay::dismiss();
    let parent = window.gtk_window().map_err(|_| STALE)?;
    if !review.valid(&window, &parent) {
        return Err(STALE);
    }
    if !review.approve(&parent)? {
        review.target.confirmation.cancel(review.target.id);
        return Ok(false);
    }
    if !review.valid(&window, &parent) || clicks.0.lock().unwrap().turn != Some(turn) {
        return Err(STALE);
    }
    let mut target = review.target;
    target
        .executor
        .execute(&mut target.confirmation, target.id)
        .map_err(|error| match error {
            ConfirmError::ExecutionFailed(()) => FAILED,
            _ => STALE,
        })?;
    Ok(true)
}
