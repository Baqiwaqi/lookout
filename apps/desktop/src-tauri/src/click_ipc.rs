use crate::{
    atspi_text::{Destination, InsertError, Owner},
    click_confirmation::{ClickConfirmation, ClickExecutor, ConfirmError, ProposalId},
    conversation::Highlight,
    desktop_overlay::{self, Layout},
    live_screen::LiveScreen,
    x11_click::X11Click,
};
use gtk::{gdk, gdk_pixbuf::PixbufLoader, glib, prelude::*};
use lookout::{Input, plain_line};
use lookout_observation::DesktopCapture;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, Window};

const LIFETIME: Duration = Duration::from_secs(30);
const STALE: &str = "Target changed or expired. Ask again.";
const FAILED: &str = "Could not verify the action. Check the target.";
const NO_FIELD: &str = "No accessible text field here. Ask again.";

#[derive(serde::Deserialize, serde::Serialize, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum InputAction {
    Click,
    Type,
    Enter,
}

impl From<&Input> for InputAction {
    fn from(input: &Input) -> Self {
        match input {
            Input::Click => Self::Click,
            Input::Type(_) => Self::Type,
            Input::Enter => Self::Enter,
        }
    }
}

enum Approved {
    Click,
    Type(Destination, String),
}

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
    proposal: Option<Input>,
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

    pub(crate) fn offer(
        &self,
        turn: u32,
        target: Target,
        preview: &str,
        proposal: Option<Input>,
    ) -> Option<String> {
        let id = target.id;
        let mut slot = self.0.lock().unwrap();
        if slot.turn != Some(turn) {
            return None;
        }
        slot.review = Some(Review {
            target,
            preview: preview.to_owned(),
            proposal,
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
    fn field_owner(&self, scale: i32) -> Option<Owner> {
        let proposal = self.confirmation.pending()?;
        self.executor.owner(&proposal.control, scale)
    }

    fn unchanged(&self) -> bool {
        self.confirmation.pending().is_some_and(|proposal| {
            self.executor.control_at(proposal.point).as_ref() == Some(&proposal.control)
        })
    }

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

    fn approve(
        &self,
        parent: &gtk::ApplicationWindow,
        action: InputAction,
    ) -> Result<Option<Approved>, &'static str> {
        let loader = PixbufLoader::with_type("png").map_err(|_| FAILED)?;
        loader
            .write(&glib::base64_decode(&self.preview))
            .map_err(|_| FAILED)?;
        loader.close().map_err(|_| FAILED)?;
        let pixels = loader.pixbuf().ok_or(FAILED)?;
        let (title, help, button, destination) = match action {
            InputAction::Enter => return Err(FAILED),
            InputAction::Click => (
                "Click the marked spot once?",
                "Lookout will recheck this area locally, move the pointer and left-click once. Cancel if the red ring is in the wrong place.",
                "Click once",
                None,
            ),
            InputAction::Type => {
                let owner = self
                    .target
                    .field_owner(parent.scale_factor())
                    .ok_or(NO_FIELD)?;
                let field = Destination::find(owner, self.target.position).ok_or(NO_FIELD)?;
                if !self.target.unchanged() {
                    return Err(STALE);
                }
                (
                    "Type in the marked field?",
                    "Check the red ring. Lookout inserts one line at the text cursor without pressing Enter.",
                    "Type once",
                    Some(field),
                )
            }
        };
        let dialog = gtk::MessageDialog::new(
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            gtk::MessageType::Question,
            gtk::ButtonsType::None,
            title,
        );
        dialog.format_secondary_text(Some(help));
        let image = gtk::Image::from_pixbuf(Some(&pixels));
        dialog.content_area().pack_start(&image, false, false, 10);
        image.show();
        let cancel = dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        let confirm = dialog.add_button(button, gtk::ResponseType::Accept);
        let input = destination.map(|field| {
            let entry = gtk::Entry::new();
            entry.set_placeholder_text(Some("Text to insert"));
            entry.set_activates_default(false);
            confirm.set_sensitive(false);
            entry.connect_changed(move |entry| confirm.set_sensitive(plain_line(&entry.text())));
            dialog.content_area().pack_start(&entry, false, false, 10);
            entry.show();
            if let Some(Input::Type(value)) = &self.proposal {
                entry.set_text(value);
                cancel.grab_focus();
            } else {
                entry.grab_focus();
            }
            (field, entry)
        });
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let accepted = dialog.run() == gtk::ResponseType::Accept && dialog.has_toplevel_focus();
        let approved = accepted.then(|| match input {
            Some((field, entry)) => Approved::Type(field, entry.text().to_string()),
            None => Approved::Click,
        });
        dialog.close();
        if let Some(display) = gdk::Display::default() {
            display.sync();
        }
        Ok(approved)
    }
}

#[tauri::command]
pub fn review_input(window: Window, id: String, action: InputAction) -> Result<bool, &'static str> {
    if !window.is_focused().unwrap_or(false) {
        return Err(STALE);
    }
    let clicks = window.state::<Clicks>();
    let (turn, mut review) = {
        let mut slot = clicks.0.lock().unwrap();
        (
            slot.turn.ok_or(STALE)?,
            slot.review
                .take_if(|review| {
                    review.target.id.token() == id
                        && review
                            .proposal
                            .as_ref()
                            .is_none_or(|input| InputAction::from(input) == action)
                })
                .ok_or(STALE)?,
        )
    };
    desktop_overlay::dismiss();
    let parent = window.gtk_window().map_err(|_| STALE)?;
    if !review.valid(&window, &parent) {
        return Err(STALE);
    }
    let live = window.state::<LiveScreen>();
    let Some(approved) = live.during_input(|| review.approve(&parent, action))? else {
        review.target.confirmation.cancel(review.target.id);
        return Ok(false);
    };
    let current = || review.valid(&window, &parent) && clicks.0.lock().unwrap().turn == Some(turn);
    if !current() {
        return Err(STALE);
    }
    if let Approved::Type(field, text) = approved {
        let owner = review
            .target
            .field_owner(parent.scale_factor())
            .ok_or(STALE)?;
        field
            .insert(&owner, review.target.position, &text, || {
                current() && review.target.unchanged()
            })
            .map_err(|error| match error {
                InsertError::Changed => STALE,
                InsertError::Unverified => "Could not verify typing. Check the field.",
            })?;
        return Ok(true);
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
