use crate::{
    atspi_text::{Destination, InsertError, Lookup, Owner},
    click_confirmation::{ClickConfirmation, ClickExecutor, ConfirmError, ProposalId},
    desktop_overlay::{self, Layout},
    live_screen::LiveScreen,
    screen_ipc::Highlight,
    x11_click::X11Click,
    x11_keys::KeyError,
};
use gtk::{
    gdk,
    gdk_pixbuf::{Pixbuf, PixbufLoader},
    glib,
    prelude::*,
};
use lookout::{Input, StepOutcome, plain_line};
use lookout_observation::DesktopCapture;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, Window};
use tokio::sync::oneshot;

const LIFETIME: Duration = Duration::from_secs(30);
const STALE: &str = "Target changed or expired. Ask again.";
const FAILED: &str = "Could not verify the action. Check the target.";
const NO_FIELD: &str = "No accessible text field here. Ask again.";
const ONE_LINE: &str = "Enter needs a one-line accessible text field. Ask again.";
const TYPING_UNVERIFIED: &str = "Could not verify typing. Check the field.";
const ENTER_FAILED: &str = "Clicked the field but did not press Enter. Check the field.";
const KEYS_FAILED: &str = "Clicked the spot but did not type. Check the field.";
const LAYOUT: &str = "Your keyboard layout cannot type this text.";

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

#[derive(Default)]
pub struct Clicks(Arc<Mutex<Slot>>);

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
        report: Option<oneshot::Sender<StepOutcome>>,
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
            report,
        });
        self.decline_after_lifetime(id);
        Some(id.token())
    }

    pub(crate) fn abandon(&self, turn: u32) -> bool {
        let mut slot = self.0.lock().unwrap();
        if slot.turn != Some(turn) {
            return false;
        }
        *slot = Slot::default();
        true
    }

    fn decline_after_lifetime(&self, id: ProposalId) {
        let state = self.0.clone();
        glib::timeout_add_once(LIFETIME, move || {
            let expired = state
                .lock()
                .unwrap()
                .review
                .take_if(|review| review.target.id == id);
            if let Some(report) = expired.and_then(|review| review.report) {
                let _ = report.send(StepOutcome::Declined);
            }
        });
    }

    fn take_review(&self, id: &str, action: InputAction) -> Result<(u32, Review), &'static str> {
        let mut slot = self.0.lock().unwrap();
        let turn = slot.turn.ok_or(STALE)?;
        let review = slot
            .review
            .take_if(|review| review.answers(id, action))
            .ok_or(STALE)?;
        Ok((turn, review))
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

    fn field_owner(&self, scale: i32) -> Option<Owner> {
        let proposal = self.confirmation.pending()?;
        self.executor.owner(&proposal.control, scale)
    }

    fn keyboard(&self) -> bool {
        self.confirmation
            .pending()
            .and_then(|proposal| u32::try_from(proposal.control.window_id).ok())
            .is_some_and(|window| self.executor.browser(window))
    }

    fn unchanged(&self) -> bool {
        self.confirmation.pending().is_some_and(|proposal| {
            self.executor.control_at(proposal.point).as_ref() == Some(&proposal.control)
        })
    }
}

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
    report: Option<oneshot::Sender<StepOutcome>>,
}

impl Review {
    fn answers(&self, id: &str, action: InputAction) -> bool {
        self.target.id.token() == id
            && self
                .proposal
                .as_ref()
                .is_none_or(|input| InputAction::from(input) == action)
    }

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
        let pixels = self.preview_pixels()?;
        let spot = self.spot(parent, action)?;
        let (title, help, button) = wording(action, matches!(spot, Spot::Keyboard));
        let dialog = question_dialog(parent, title, help, &pixels);
        let cancel = dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        let confirm = dialog.add_button(button, gtk::ResponseType::Accept);
        let text =
            (action == InputAction::Type).then(|| self.text_input(&dialog, &cancel, confirm));
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let accepted = dialog.run() == gtk::ResponseType::Accept && dialog.has_toplevel_focus();
        let approved = accepted.then(|| Approved::from_review(spot, text.map(Text::value)));
        close_and_sync(&dialog);
        Ok(approved)
    }

    fn preview_pixels(&self) -> Result<Pixbuf, &'static str> {
        let loader = PixbufLoader::with_type("png").map_err(|_| FAILED)?;
        loader
            .write(&glib::base64_decode(&self.preview))
            .map_err(|_| FAILED)?;
        loader.close().map_err(|_| FAILED)?;
        loader.pixbuf().ok_or(FAILED)
    }

    fn spot(
        &self,
        parent: &gtk::ApplicationWindow,
        action: InputAction,
    ) -> Result<Spot, &'static str> {
        let missing = match action {
            InputAction::Click => return Ok(Spot::Click),
            InputAction::Type => NO_FIELD,
            InputAction::Enter => ONE_LINE,
        };
        let owner = self
            .target
            .field_owner(parent.scale_factor())
            .ok_or(missing)?;
        let spot = match Destination::find(owner, self.target.position) {
            Lookup::Field(field) if action == InputAction::Type || field.single_line() => {
                Spot::Field(field)
            }
            Lookup::Unknown if self.target.keyboard() => Spot::Keyboard,
            Lookup::Field(_) | Lookup::Refused | Lookup::Unknown => return Err(missing),
        };
        if !self.target.unchanged() {
            return Err(STALE);
        }
        Ok(spot)
    }

    fn text_input(
        &self,
        dialog: &gtk::MessageDialog,
        cancel: &gtk::Widget,
        confirm: gtk::Widget,
    ) -> Text {
        match proposed_text(self.proposal.as_ref()) {
            Some(value) => show_proposed_text(dialog, cancel, &confirm, value),
            None => add_text_entry(dialog, confirm),
        }
    }

    fn perform(
        &mut self,
        parent: &gtk::ApplicationWindow,
        approved: Approved,
        current: impl Fn(&Self) -> bool,
    ) -> Result<(), &'static str> {
        match approved {
            Approved::Type(field, text) => self.insert_text(parent, field, &text, current),
            Approved::Enter(field) => self.press_enter_in_field(parent, &field),
            Approved::KeyboardType(text) => self.type_with_keyboard(parent, &text),
            Approved::KeyboardEnter => self.press_enter_with_keyboard(parent),
            Approved::Click => self.click(),
        }
    }

    fn insert_text(
        &self,
        parent: &gtk::ApplicationWindow,
        field: Destination,
        text: &str,
        current: impl Fn(&Self) -> bool,
    ) -> Result<(), &'static str> {
        let owner = self
            .target
            .field_owner(parent.scale_factor())
            .ok_or(STALE)?;
        field
            .insert(&owner, self.target.position, text, || {
                current(self) && self.target.unchanged()
            })
            .map_err(|error| match error {
                InsertError::Changed => STALE,
                InsertError::Unverified => TYPING_UNVERIFIED,
            })
    }

    fn press_enter_in_field(
        &mut self,
        parent: &gtk::ApplicationWindow,
        field: &Destination,
    ) -> Result<(), &'static str> {
        let position = self.target.position;
        let owner = self
            .target
            .field_owner(parent.scale_factor())
            .ok_or(STALE)?;
        if !field.unchanged(&owner, position) {
            return Err(STALE);
        }
        let target = &mut self.target;
        target
            .executor
            .press_enter(&mut target.confirmation, target.id, || {
                field.focused(&owner, position)
            })
            .map_err(|error| key_failure(error, ENTER_FAILED))
    }

    fn type_with_keyboard(
        &mut self,
        parent: &gtk::ApplicationWindow,
        text: &str,
    ) -> Result<(), &'static str> {
        self.still_keyboard(parent, InputAction::Type)?;
        let target = &mut self.target;
        target
            .executor
            .type_text(&mut target.confirmation, target.id, text)
            .map_err(|error| key_failure(error, KEYS_FAILED))
    }

    fn press_enter_with_keyboard(
        &mut self,
        parent: &gtk::ApplicationWindow,
    ) -> Result<(), &'static str> {
        self.still_keyboard(parent, InputAction::Enter)?;
        let target = &mut self.target;
        target
            .executor
            .press_enter(&mut target.confirmation, target.id, || true)
            .map_err(|error| key_failure(error, ENTER_FAILED))
    }

    fn still_keyboard(
        &self,
        parent: &gtk::ApplicationWindow,
        action: InputAction,
    ) -> Result<(), &'static str> {
        match self.spot(parent, action)? {
            Spot::Keyboard => Ok(()),
            Spot::Click | Spot::Field(_) => Err(STALE),
        }
    }

    fn click(&mut self) -> Result<(), &'static str> {
        let target = &mut self.target;
        target
            .executor
            .execute(&mut target.confirmation, target.id)
            .map_err(|error| match error {
                ConfirmError::ExecutionFailed(()) => FAILED,
                _ => STALE,
            })
    }
}

enum Spot {
    Click,
    Field(Destination),
    Keyboard,
}

enum Approved {
    Click,
    Type(Destination, String),
    Enter(Destination),
    KeyboardType(String),
    KeyboardEnter,
}

impl Approved {
    fn from_review(spot: Spot, text: Option<String>) -> Self {
        match (spot, text) {
            (Spot::Field(field), Some(text)) => Self::Type(field, text),
            (Spot::Field(field), None) => Self::Enter(field),
            (Spot::Keyboard, Some(text)) => Self::KeyboardType(text),
            (Spot::Keyboard, None) => Self::KeyboardEnter,
            (Spot::Click, _) => Self::Click,
        }
    }
}

enum Text {
    Proposed(String),
    Entered(gtk::Entry),
}

impl Text {
    fn value(self) -> String {
        match self {
            Self::Proposed(value) => value,
            Self::Entered(entry) => entry.text().to_string(),
        }
    }
}

pub(crate) fn step_outcome(result: &Result<bool, &str>) -> StepOutcome {
    match result {
        Ok(true) => StepOutcome::Executed,
        Ok(false) => StepOutcome::Declined,
        Err(FAILED | TYPING_UNVERIFIED | ENTER_FAILED | KEYS_FAILED) => StepOutcome::Unverified,
        Err(_) => StepOutcome::Stale,
    }
}

#[tauri::command]
pub fn review_input(window: Window, id: String, action: InputAction) -> Result<bool, &'static str> {
    if !window.is_focused().unwrap_or(false) {
        return Err(STALE);
    }
    let clicks = window.state::<Clicks>();
    let (turn, mut review) = clicks.take_review(&id, action)?;
    let report = review.report.take();
    let result = window.state::<LiveScreen>().during_input(
        || run_review(&window, &clicks, turn, review, action),
        input_was_sent,
    );
    if let Some(report) = report {
        let _ = report.send(step_outcome(&result));
    }
    result
}

fn run_review(
    window: &Window,
    clicks: &Clicks,
    turn: u32,
    mut review: Review,
    action: InputAction,
) -> Result<bool, &'static str> {
    desktop_overlay::dismiss();
    let parent = window.gtk_window().map_err(|_| STALE)?;
    if !review.valid(window, &parent) {
        return Err(STALE);
    }
    let Some(approved) = review.approve(&parent, action)? else {
        review.target.confirmation.cancel(review.target.id);
        return Ok(false);
    };
    let current = |review: &Review| {
        review.valid(window, &parent) && clicks.0.lock().unwrap().turn == Some(turn)
    };
    if !current(&review) {
        return Err(STALE);
    }
    review.perform(&parent, approved, current)?;
    Ok(true)
}

fn input_was_sent(result: &Result<bool, &'static str>) -> bool {
    matches!(
        step_outcome(result),
        StepOutcome::Executed | StepOutcome::Unverified
    )
}

fn wording(action: InputAction, keyboard: bool) -> (&'static str, &'static str, &'static str) {
    match action {
        InputAction::Click => (
            "Click the marked spot once?",
            "Lookout will recheck this area locally, move the pointer and left-click once. Cancel if the red ring is in the wrong place.",
            "Click once",
        ),
        InputAction::Type if keyboard => (
            "Type at the marked spot with the keyboard?",
            "Lookout cannot check this field. It will click the marked spot, wait for that window to take focus and type one line with the keyboard, without pressing Enter. Cancel if the red ring is not on a text field.",
            "Type once",
        ),
        InputAction::Type => (
            "Type in the marked field?",
            "Check the red ring. Lookout inserts one line at the text cursor without pressing Enter.",
            "Type once",
        ),
        InputAction::Enter if keyboard => (
            "Press Enter at the marked spot?",
            "Lookout cannot check this field. It will click the marked spot, wait for that window to take focus and press Enter once. Enter may submit a form or send a message.",
            "Press Enter",
        ),
        InputAction::Enter => (
            "Press Enter in the marked field?",
            "Lookout will recheck this field, click it, wait for it to take focus and press Enter once. Enter may submit a form or send a message.",
            "Press Enter",
        ),
    }
}

fn question_dialog(
    parent: &gtk::ApplicationWindow,
    title: &str,
    help: &str,
    pixels: &Pixbuf,
) -> gtk::MessageDialog {
    let dialog = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Question,
        gtk::ButtonsType::None,
        title,
    );
    dialog.format_secondary_text(Some(help));
    let image = gtk::Image::from_pixbuf(Some(pixels));
    dialog.content_area().pack_start(&image, false, false, 10);
    image.show();
    dialog
}

fn proposed_text(proposal: Option<&Input>) -> Option<&str> {
    match proposal {
        Some(Input::Type(value)) => Some(value),
        Some(Input::Click | Input::Enter) | None => None,
    }
}

fn show_proposed_text(
    dialog: &gtk::MessageDialog,
    cancel: &gtk::Widget,
    confirm: &gtk::Widget,
    value: &str,
) -> Text {
    let label = gtk::Label::new(Some(value));
    label.set_line_wrap(true);
    label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_selectable(true);
    label.set_xalign(0.0);
    confirm.set_sensitive(plain_line(value));
    dialog.content_area().pack_start(&label, false, false, 10);
    label.show();
    cancel.grab_focus();
    Text::Proposed(value.to_owned())
}

fn add_text_entry(dialog: &gtk::MessageDialog, confirm: gtk::Widget) -> Text {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Text to insert"));
    entry.set_activates_default(false);
    confirm.set_sensitive(false);
    entry.connect_changed(move |entry| confirm.set_sensitive(plain_line(&entry.text())));
    dialog.content_area().pack_start(&entry, false, false, 10);
    entry.show();
    entry.grab_focus();
    Text::Entered(entry)
}

fn close_and_sync(dialog: &gtk::MessageDialog) {
    dialog.close();
    if let Some(display) = gdk::Display::default() {
        display.sync();
    }
}

fn key_failure(error: KeyError, keys_not_sent: &'static str) -> &'static str {
    match error {
        KeyError::Stale => STALE,
        KeyError::Click => FAILED,
        KeyError::Key => keys_not_sent,
        KeyError::Layout => LAYOUT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_proposed_type_step_fixes_the_text() {
        assert_eq!(proposed_text(Some(&Input::Type("Tim".into()))), Some("Tim"));
        assert_eq!(proposed_text(Some(&Input::Click)), None);
        assert_eq!(proposed_text(Some(&Input::Enter)), None);
        assert_eq!(proposed_text(None), None);
    }

    #[test]
    fn each_review_result_maps_to_the_checked_step_outcome() {
        assert_eq!(step_outcome(&Ok(true)), StepOutcome::Executed);
        assert_eq!(step_outcome(&Ok(false)), StepOutcome::Declined);
        for error in [FAILED, TYPING_UNVERIFIED, ENTER_FAILED, KEYS_FAILED] {
            assert_eq!(
                step_outcome(&Err(error)),
                StepOutcome::Unverified,
                "{error}"
            );
        }
        for error in [STALE, NO_FIELD, ONE_LINE, LAYOUT, "Unexpected"] {
            assert_eq!(step_outcome(&Err(error)), StepOutcome::Stale, "{error}");
        }
    }
}
