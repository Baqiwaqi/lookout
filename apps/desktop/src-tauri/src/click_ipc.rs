use crate::{
    applications::{self, Application},
    atspi_text::{Destination, InsertError, Lookup, Owner},
    click_confirmation::{
        ClickConfirmation, ClickExecutor, ConfirmError, DesktopPoint, ProposalId,
    },
    desktop_overlay,
    live_screen::{LiveScreen, OPEN_SETTLE, SETTLE, StepConsent},
    window_dock,
    x11_click::X11Click,
    x11_keys::KeyError,
    x11_layout::Layout,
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
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, Window};
use tokio::sync::oneshot;

const LIFETIME: Duration = Duration::from_secs(30);
const ARM_DELAY: Duration = Duration::from_millis(600);
const STALE: &str = "Target changed or expired. Ask again.";
const FAILED: &str = "Could not verify the action. Check the target.";
const COVERED: &str = "Lookout was in the way and moved aside.";
const NO_FIELD: &str = "No accessible text field here. Ask again.";
const ONE_LINE: &str = "Enter needs a one-line accessible text field. Ask again.";
const TYPING_UNVERIFIED: &str = "Could not verify typing. Check the field.";
const ENTER_FAILED: &str = "Clicked the field but did not press Enter. Check the field.";
const KEYS_FAILED: &str = "Clicked the spot but did not type. Check the field.";
const LAYOUT: &str = "Your keyboard layout cannot type this text.";
const OPEN_HELP: &str = "Lookout starts this application without a file or an address. Cancel if you did not ask for it.";

#[derive(serde::Deserialize, serde::Serialize, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum InputAction {
    Click,
    ClickMoving,
    Type,
    Enter,
    Scroll,
    Open,
}

impl InputAction {
    fn gesture(self) -> Option<Gesture> {
        match self {
            Self::Click => Some(Gesture::Click),
            Self::Type => Some(Gesture::Type),
            Self::Enter => Some(Gesture::Enter),
            Self::ClickMoving => Some(Gesture::ClickMoving),
            Self::Scroll => Some(Gesture::Scroll),
            Self::Open => None,
        }
    }
}

impl From<&Input> for InputAction {
    fn from(input: &Input) -> Self {
        match input {
            Input::Click => Self::Click,
            Input::Type(_) => Self::Type,
            Input::Enter => Self::Enter,
            Input::ClickMoving => Self::ClickMoving,
            Input::Scroll(_) => Self::Scroll,
        }
    }
}

pub struct Clicks<T = Target>(Arc<Mutex<Slot<T>>>);

impl<T> Default for Clicks<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Slot::default())))
    }
}

impl<T> Clicks<T> {
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Slot::default();
    }

    pub(crate) fn begin(&self, turn: u32) {
        *self.0.lock().unwrap() = Slot {
            turn: Some(turn),
            review: None,
        };
    }

    pub(crate) fn abandon(&self, turn: u32) -> bool {
        let mut slot = self.0.lock().unwrap();
        if slot.turn != Some(turn) {
            return false;
        }
        *slot = Slot::default();
        true
    }

    fn current(&self, turn: u32) -> bool {
        self.0.lock().unwrap().turn == Some(turn)
    }
}

impl<T: Send + 'static> Clicks<T> {
    pub(crate) fn offer(
        &self,
        turn: u32,
        target: T,
        preview: &str,
        proposal: Option<Input>,
        report: Option<oneshot::Sender<StepOutcome>>,
    ) -> Option<String>
    where
        T: Proposed,
    {
        let id = target.id();
        let input = InputReview {
            target,
            preview: preview.to_owned(),
            proposal,
        };
        self.offer_review(turn, id, Step::Input(input), report)
    }

    pub(crate) fn offer_open(
        &self,
        turn: u32,
        application: Application,
        report: oneshot::Sender<StepOutcome>,
    ) -> Option<String> {
        let step = Step::Open(application);
        self.offer_review(turn, ProposalId::next(), step, Some(report))
    }

    fn offer_review(
        &self,
        turn: u32,
        id: ProposalId,
        step: Step<T>,
        report: Option<oneshot::Sender<StepOutcome>>,
    ) -> Option<String> {
        let mut slot = self.0.lock().unwrap();
        if slot.turn != Some(turn) {
            return None;
        }
        slot.review = Some(Review {
            id,
            step,
            expires: Instant::now() + LIFETIME,
            report,
        });
        self.decline_after_lifetime(id);
        Some(id.token())
    }

    fn decline_after_lifetime(&self, id: ProposalId) {
        let state = self.0.clone();
        glib::timeout_add_once(LIFETIME, move || {
            let expired = state
                .lock()
                .unwrap()
                .review
                .take_if(|review| review.id == id);
            if let Some(report) = expired.and_then(|review| review.report) {
                let _ = report.send(StepOutcome::Declined);
            }
        });
    }

    fn take_review(&self, id: &str, action: InputAction) -> Result<(u32, Review<T>), &'static str> {
        let mut slot = self.0.lock().unwrap();
        let turn = slot.turn.ok_or(STALE)?;
        let review = slot
            .review
            .take_if(|review| review.answers(id, action))
            .ok_or(STALE)?;
        Ok((turn, review))
    }
}

pub(crate) trait Proposed {
    fn id(&self) -> ProposalId;
}

pub struct Target {
    id: ProposalId,
    confirmation: ClickConfirmation,
    executor: X11Click,
    layout: Layout,
    position: (i32, i32),
    live: u32,
}

impl Target {
    pub(crate) fn prepare(
        layout: &Layout,
        capture: &DesktopCapture,
        point: DesktopPoint,
        live: u32,
        input: Option<&Input>,
    ) -> Option<Self> {
        let position = layout.logical(point);
        let patch = capture.click_patch(point.x, point.y)?;
        let executor = X11Click::open(patch, input)?;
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

impl Proposed for Target {
    fn id(&self) -> ProposalId {
        self.id
    }
}

struct Slot<T> {
    turn: Option<u32>,
    review: Option<Review<T>>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            turn: None,
            review: None,
        }
    }
}

struct Review<T = Target> {
    id: ProposalId,
    step: Step<T>,
    expires: Instant,
    report: Option<oneshot::Sender<StepOutcome>>,
}

impl<T> Review<T> {
    fn answers(&self, id: &str, action: InputAction) -> bool {
        self.id.token() == id
            && match &self.step {
                Step::Input(input) => input.accepts(action),
                Step::Open(_) => action == InputAction::Open,
            }
    }
}

enum Step<T = Target> {
    Input(InputReview<T>),
    Open(Application),
}

struct InputReview<T = Target> {
    target: T,
    preview: String,
    proposal: Option<Input>,
}

impl<T> InputReview<T> {
    fn accepts(&self, action: InputAction) -> bool {
        action.gesture().is_some()
            && self
                .proposal
                .as_ref()
                .is_none_or(|input| InputAction::from(input) == action)
    }
}

impl InputReview {
    fn valid(&self, reviewing: &Reviewing) -> bool {
        reviewing.current()
            && Layout::current().as_ref() == Some(&self.target.layout)
            && !desktop_overlay::covers_target(
                &reviewing.parent,
                self.target.position.0,
                self.target.position.1,
            )
            && reviewing
                .window
                .state::<LiveScreen>()
                .latest(self.target.live, Instant::now())
                .is_some()
    }

    fn approval(
        &self,
        reviewing: &Reviewing,
        gesture: Gesture,
    ) -> Result<Option<Approved>, &'static str> {
        if reviewing.asks {
            return self.approve(reviewing, gesture);
        }
        self.approve_without_asking(&reviewing.parent, gesture)
    }

    fn approve(
        &self,
        reviewing: &Reviewing,
        gesture: Gesture,
    ) -> Result<Option<Approved>, &'static str> {
        let parent = &reviewing.parent;
        let pixels = self.preview_pixels()?;
        let spot = self.spot(parent, gesture)?;
        let (title, help, button) = wording(gesture, matches!(spot, Spot::Keyboard));
        let dialog = question_dialog(parent, title, help);
        show_preview(&dialog, &pixels);
        let cancel = dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        let confirm = ActionButton::new(dialog.add_button(button, gtk::ResponseType::Accept));
        let text = (gesture == Gesture::Type).then(|| self.text_input(&dialog, &cancel, &confirm));
        let accepted = run_confirmation(&dialog, &confirm, text.clone(), reviewing.expires);
        let approved = accepted.then(|| Approved::from_review(spot, text.map(Text::value)));
        close_and_sync(&dialog);
        Ok(approved)
    }

    fn approve_without_asking(
        &self,
        parent: &gtk::ApplicationWindow,
        gesture: Gesture,
    ) -> Result<Option<Approved>, &'static str> {
        let spot = self.spot(parent, gesture)?;
        let text = proposed_text(self.proposal.as_ref());
        Ok(match (gesture, text) {
            (Gesture::Type, Some(text)) if plain_line(text) => {
                Some(Approved::from_review(spot, Some(text.to_owned())))
            }
            (Gesture::Type, _) => None,
            (_, _) => Some(Approved::from_review(spot, None)),
        })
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
        gesture: Gesture,
    ) -> Result<Spot, &'static str> {
        let missing = match gesture {
            Gesture::Click | Gesture::ClickMoving | Gesture::Scroll => return Ok(Spot::Click),
            Gesture::Type => NO_FIELD,
            Gesture::Enter => ONE_LINE,
        };
        let owner = self
            .target
            .field_owner(parent.scale_factor())
            .ok_or(missing)?;
        let spot = match Destination::find(owner, self.target.position) {
            Lookup::Field(field) if gesture == Gesture::Type || field.single_line() => {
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
        confirm: &ActionButton,
    ) -> Text {
        match proposed_text(self.proposal.as_ref()) {
            Some(value) => show_proposed_text(dialog, cancel, value),
            None => add_text_entry(dialog, confirm.clone()),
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
        self.still_keyboard(parent, Gesture::Type)?;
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
        self.still_keyboard(parent, Gesture::Enter)?;
        let target = &mut self.target;
        target
            .executor
            .press_enter(&mut target.confirmation, target.id, || true)
            .map_err(|error| key_failure(error, ENTER_FAILED))
    }

    fn still_keyboard(
        &self,
        parent: &gtk::ApplicationWindow,
        gesture: Gesture,
    ) -> Result<(), &'static str> {
        match self.spot(parent, gesture)? {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gesture {
    Click,
    ClickMoving,
    Type,
    Enter,
    Scroll,
}

struct Reviewing<'a> {
    window: &'a Window,
    parent: gtk::ApplicationWindow,
    clicks: &'a Clicks,
    turn: u32,
    expires: Instant,
    asks: bool,
}

impl Reviewing<'_> {
    fn current(&self) -> bool {
        Instant::now() < self.expires && self.parent.is_mapped() && self.clicks.current(self.turn)
    }
}

enum ReviewError {
    Refused(&'static str),
    NotOpened(String),
}

impl ReviewError {
    fn message(self) -> String {
        match self {
            Self::Refused(message) => message.to_owned(),
            Self::NotOpened(name) => format!("Could not open {name}."),
        }
    }
}

impl From<&'static str> for ReviewError {
    fn from(message: &'static str) -> Self {
        Self::Refused(message)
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

#[derive(Clone)]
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

    fn ready(&self) -> bool {
        match self {
            Self::Proposed(value) => plain_line(value),
            Self::Entered(entry) => plain_line(&entry.text()),
        }
    }
}

#[derive(Clone)]
struct ActionButton {
    button: gtk::Widget,
    armed: Rc<Cell<bool>>,
}

impl ActionButton {
    fn new(button: gtk::Widget) -> Self {
        button.set_sensitive(false);
        Self {
            button,
            armed: Rc::default(),
        }
    }

    fn update(&self, ready: bool) {
        self.button.set_sensitive(self.armed.get() && ready);
    }

    fn arm_when_shown(&self, dialog: &gtk::MessageDialog, text: Option<Text>) {
        let action = self.clone();
        dialog.connect_map(move |_| {
            action.armed.set(false);
            action.update(false);
            let action = action.clone();
            let text = text.clone();
            glib::timeout_add_local_once(ARM_DELAY, move || {
                action.armed.set(true);
                action.update(text.as_ref().is_none_or(Text::ready));
            });
        });
    }
}

#[tauri::command]
pub fn review_input(window: Window, id: String, action: InputAction) -> Result<bool, String> {
    let clicks = window.state::<Clicks>();
    let (turn, mut review) = clicks.take_review(&id, action).map_err(str::to_owned)?;
    let report = review.report.take();
    let result = window.state::<LiveScreen>().during_input(
        || run_review(&window, &clicks, turn, review, action),
        |result| settle_after(step_outcome(result), action),
    );
    if let Some(report) = report {
        let _ = report.send(step_outcome(&result));
    }
    result.map_err(ReviewError::message)
}

fn run_review(
    window: &Window,
    clicks: &Clicks,
    turn: u32,
    review: Review,
    action: InputAction,
) -> Result<bool, ReviewError> {
    desktop_overlay::dismiss();
    let reviewing = Reviewing {
        window,
        parent: window.gtk_window().map_err(|_| STALE)?,
        clicks,
        turn,
        expires: review.expires,
        asks: asks(window.state::<LiveScreen>().steps(), &review.step),
    };
    match (review.step, action.gesture()) {
        (Step::Input(input), Some(gesture)) => run_input_review(&reviewing, input, gesture),
        (Step::Open(application), None) => run_open_review(&reviewing, &application),
        (Step::Input(_) | Step::Open(_), _) => Err(STALE.into()),
    }
}

fn run_input_review(
    reviewing: &Reviewing,
    mut input: InputReview,
    gesture: Gesture,
) -> Result<bool, ReviewError> {
    if window_dock::uncover(&reviewing.parent, input.target.position) {
        return Err(COVERED.into());
    }
    if !input.valid(reviewing) {
        return Err(STALE.into());
    }
    let Some(approved) = input.approval(reviewing, gesture)? else {
        input.target.confirmation.cancel(input.target.id);
        return Ok(false);
    };
    let current = |input: &InputReview| input.valid(reviewing);
    if !current(&input) {
        return Err(STALE.into());
    }
    input.perform(&reviewing.parent, approved, current)?;
    Ok(true)
}

fn run_open_review(reviewing: &Reviewing, application: &Application) -> Result<bool, ReviewError> {
    if !reviewing.current() {
        return Err(STALE.into());
    }
    if reviewing.asks && !confirm_open(reviewing, &application.name) {
        return Ok(false);
    }
    if !reviewing.current() {
        return Err(STALE.into());
    }
    applications::launch(application)
        .map_err(|_| ReviewError::NotOpened(application.name.clone()))?;
    Ok(true)
}

fn asks<T>(steps: StepConsent, step: &Step<T>) -> bool {
    match (steps, step) {
        (StepConsent::AskEach, _) => true,
        (StepConsent::AllowAll, Step::Input(input)) => input.proposal.is_none(),
        (StepConsent::AllowAll, Step::Open(_)) => false,
    }
}

fn step_outcome(result: &Result<bool, ReviewError>) -> StepOutcome {
    match result {
        Ok(true) => StepOutcome::Executed,
        Ok(false) => StepOutcome::Declined,
        Err(ReviewError::Refused(FAILED | TYPING_UNVERIFIED | ENTER_FAILED | KEYS_FAILED))
        | Err(ReviewError::NotOpened(_)) => StepOutcome::Unverified,
        Err(ReviewError::Refused(_)) => StepOutcome::Stale,
    }
}

fn settle_after(outcome: StepOutcome, action: InputAction) -> Duration {
    match (outcome, action) {
        (StepOutcome::Executed, InputAction::Open) => OPEN_SETTLE,
        (StepOutcome::Executed | StepOutcome::Unverified, _) => SETTLE,
        (StepOutcome::Declined | StepOutcome::Stale, _) => Duration::ZERO,
    }
}

fn confirm_open(reviewing: &Reviewing, name: &str) -> bool {
    let dialog = question_dialog(&reviewing.parent, &format!("Open {name}?"), OPEN_HELP);
    let cancel = dialog.add_button("Cancel", gtk::ResponseType::Cancel);
    let confirm = ActionButton::new(dialog.add_button("Open once", gtk::ResponseType::Accept));
    cancel.grab_focus();
    let accepted = run_confirmation(&dialog, &confirm, None, reviewing.expires);
    close_and_sync(&dialog);
    accepted
}

fn wording(gesture: Gesture, keyboard: bool) -> (&'static str, &'static str, &'static str) {
    match gesture {
        Gesture::Click => (
            "Click the marked spot once?",
            "Lookout will recheck this area locally, move the pointer and left-click once. Cancel if the red ring is in the wrong place.",
            "Click once",
        ),
        Gesture::ClickMoving => (
            "Click the marked spot once?",
            "The picture here is moving, so Lookout only rechecks that the same window is still there. It moves the pointer and left-clicks once. Cancel if the red ring is in the wrong place.",
            "Click once",
        ),
        Gesture::Scroll => (
            "Scroll at the marked spot?",
            "Lookout moves the pointer to the red ring and turns the mouse wheel by about half a screen.",
            "Scroll once",
        ),
        Gesture::Type if keyboard => (
            "Type at the marked spot with the keyboard?",
            "Lookout cannot check this field. It will click the marked spot, wait for that window to take focus and type one line with the keyboard, without pressing Enter. Cancel if the red ring is not on a text field.",
            "Type once",
        ),
        Gesture::Type => (
            "Type in the marked field?",
            "Check the red ring. Lookout inserts one line at the text cursor without pressing Enter.",
            "Type once",
        ),
        Gesture::Enter if keyboard => (
            "Press Enter at the marked spot?",
            "Lookout cannot check this field. It will click the marked spot, wait for that window to take focus and press Enter once. Enter may submit a form or send a message.",
            "Press Enter",
        ),
        Gesture::Enter => (
            "Press Enter in the marked field?",
            "Lookout will recheck this field, click it, wait for it to take focus and press Enter once. Enter may submit a form or send a message.",
            "Press Enter",
        ),
    }
}

fn question_dialog(parent: &gtk::ApplicationWindow, title: &str, help: &str) -> gtk::MessageDialog {
    let dialog = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Question,
        gtk::ButtonsType::None,
        title,
    );
    dialog.format_secondary_text(Some(help));
    dialog
}

fn show_preview(dialog: &gtk::MessageDialog, pixels: &Pixbuf) {
    let image = gtk::Image::from_pixbuf(Some(pixels));
    dialog.content_area().pack_start(&image, false, false, 10);
    image.show();
}

fn proposed_text(proposal: Option<&Input>) -> Option<&str> {
    match proposal {
        Some(Input::Type(value)) => Some(value),
        Some(Input::Click | Input::ClickMoving | Input::Enter | Input::Scroll(_)) | None => None,
    }
}

fn show_proposed_text(dialog: &gtk::MessageDialog, cancel: &gtk::Widget, value: &str) -> Text {
    let label = gtk::Label::new(Some(value));
    label.set_line_wrap(true);
    label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_selectable(true);
    label.set_xalign(0.0);
    dialog.content_area().pack_start(&label, false, false, 10);
    label.show();
    cancel.grab_focus();
    Text::Proposed(value.to_owned())
}

fn add_text_entry(dialog: &gtk::MessageDialog, confirm: ActionButton) -> Text {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Text to insert"));
    entry.set_activates_default(false);
    entry.connect_changed(move |entry| confirm.update(plain_line(&entry.text())));
    dialog.content_area().pack_start(&entry, false, false, 10);
    entry.show();
    entry.grab_focus();
    Text::Entered(entry)
}

fn run_confirmation(
    dialog: &gtk::MessageDialog,
    confirm: &ActionButton,
    text: Option<Text>,
    expires: Instant,
) -> bool {
    confirm.arm_when_shown(dialog, text);
    dialog.set_default_response(gtk::ResponseType::Cancel);
    cancel_when_expired(dialog, expires);
    run_above_others(dialog) == gtk::ResponseType::Accept && dialog.has_toplevel_focus()
}

fn cancel_when_expired(dialog: &gtk::MessageDialog, expires: Instant) {
    let open = dialog.downgrade();
    let remaining = expires.saturating_duration_since(Instant::now());
    glib::timeout_add_local_once(remaining, move || {
        if let Some(dialog) = open.upgrade().filter(|dialog| dialog.is_visible()) {
            dialog.response(gtk::ResponseType::Cancel);
        }
    });
}

fn run_above_others(dialog: &gtk::MessageDialog) -> gtk::ResponseType {
    dialog.set_keep_above(true);
    dialog.present();
    dialog.run()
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
    use crate::click_confirmation::{Control, DesktopPoint};
    use lookout::Direction;

    impl Proposed for ProposalId {
        fn id(&self) -> ProposalId {
            *self
        }
    }

    fn proposal() -> ProposalId {
        let control = Control {
            window_id: 7,
            control_id: "search".into(),
        };
        ClickConfirmation::default()
            .propose(control, DesktopPoint { x: 4, y: 5 })
            .unwrap()
    }

    fn firefox() -> Application {
        Application {
            id: "firefox.desktop".into(),
            name: "Firefox".into(),
        }
    }

    #[test]
    fn only_the_current_turn_can_offer_a_review() {
        let clicks = Clicks::<ProposalId>::default();
        assert!(clicks.offer(1, proposal(), "png", None, None).is_none());
        clicks.begin(1);
        assert!(clicks.offer(2, proposal(), "png", None, None).is_none());
        let (report, _) = oneshot::channel();
        assert!(clicks.offer_open(2, firefox(), report).is_none());
        let id = clicks.offer(1, proposal(), "png", None, None).unwrap();
        assert!(!clicks.abandon(2));
        assert!(clicks.abandon(1));
        assert!(clicks.take_review(&id, InputAction::Click).is_err());
    }

    #[test]
    fn a_review_answers_once_for_its_proposal_and_action() {
        let clicks = Clicks::<ProposalId>::default();
        clicks.begin(3);
        let id = clicks
            .offer(3, proposal(), "png", Some(Input::Enter), None)
            .unwrap();
        assert!(clicks.take_review(&id, InputAction::Click).is_err());
        assert!(
            clicks
                .take_review(&proposal().token(), InputAction::Enter)
                .is_err()
        );
        let (turn, review) = clicks.take_review(&id, InputAction::Enter).unwrap();
        assert_eq!(turn, 3);
        assert_eq!(review.id.token(), id);
        assert!(matches!(review.step, Step::Input(input) if input.target.token() == id));
        assert!(clicks.take_review(&id, InputAction::Enter).is_err());
    }

    #[test]
    fn a_pointed_reply_answers_any_input_but_never_an_open() {
        let clicks = Clicks::<ProposalId>::default();
        clicks.begin(1);
        let id = clicks.offer(1, proposal(), "png", None, None).unwrap();
        assert!(clicks.take_review(&id, InputAction::Open).is_err());
        assert!(clicks.take_review(&id, InputAction::Type).is_ok());
    }

    #[test]
    fn an_open_review_answers_once_and_only_to_open() {
        let clicks = Clicks::<ProposalId>::default();
        clicks.begin(4);
        let (report, _) = oneshot::channel();
        let id = clicks.offer_open(4, firefox(), report).unwrap();
        for action in [InputAction::Click, InputAction::Type, InputAction::Enter] {
            assert!(clicks.take_review(&id, action).is_err());
        }
        let (turn, review) = clicks.take_review(&id, InputAction::Open).unwrap();
        assert_eq!(turn, 4);
        assert!(review.report.is_some());
        assert!(matches!(review.step, Step::Open(application) if application == firefox()));
        assert!(clicks.take_review(&id, InputAction::Open).is_err());
    }

    #[test]
    fn a_review_expires_after_its_lifetime() {
        let clicks = Clicks::<ProposalId>::default();
        clicks.begin(1);
        let offered = Instant::now();
        let (report, _) = oneshot::channel();
        let id = clicks.offer_open(1, firefox(), report).unwrap();
        let (_, review) = clicks.take_review(&id, InputAction::Open).unwrap();
        assert!(offered + LIFETIME <= review.expires);
        assert!(review.expires <= Instant::now() + LIFETIME);
    }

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
                step_outcome(&Err(error.into())),
                StepOutcome::Unverified,
                "{error}"
            );
        }
        for error in [STALE, COVERED, NO_FIELD, ONE_LINE, LAYOUT, "Unexpected"] {
            assert_eq!(
                step_outcome(&Err(error.into())),
                StepOutcome::Stale,
                "{error}"
            );
        }
        let not_opened = ReviewError::NotOpened("Firefox".into());
        assert_eq!(not_opened.message(), "Could not open Firefox.");
        let not_opened = Err(ReviewError::NotOpened("Firefox".into()));
        assert_eq!(step_outcome(&not_opened), StepOutcome::Unverified);
    }

    #[test]
    fn an_opened_application_gets_longer_to_settle_than_input() {
        assert_eq!(
            settle_after(StepOutcome::Executed, InputAction::Open),
            OPEN_SETTLE
        );
        for action in [InputAction::Click, InputAction::Type, InputAction::Enter] {
            assert_eq!(settle_after(StepOutcome::Executed, action), SETTLE);
            assert_eq!(settle_after(StepOutcome::Unverified, action), SETTLE);
        }
        assert_eq!(
            settle_after(StepOutcome::Unverified, InputAction::Open),
            SETTLE
        );
        for action in [InputAction::Click, InputAction::Open] {
            for outcome in [StepOutcome::Declined, StepOutcome::Stale] {
                assert_eq!(settle_after(outcome, action), Duration::ZERO);
            }
        }
    }

    #[test]
    fn only_steps_the_task_proposed_skip_the_dialog_when_the_session_allows_all() {
        let input = |input: Option<Input>| {
            Step::Input(InputReview {
                target: proposal(),
                preview: "png".into(),
                proposal: input,
            })
        };
        let proposed = [
            input(Some(Input::Click)),
            input(Some(Input::Type("Tim".into()))),
            input(Some(Input::Enter)),
            input(Some(Input::ClickMoving)),
            input(Some(Input::Scroll(Direction::Down))),
            Step::Open(firefox()),
        ];
        for step in &proposed {
            assert!(asks(StepConsent::AskEach, step));
            assert!(!asks(StepConsent::AllowAll, step));
        }
        let pointed = input(None);
        assert!(asks(StepConsent::AskEach, &pointed));
        assert!(asks(StepConsent::AllowAll, &pointed));
    }
}
