use lookout_desktop::click_confirmation::{
    AlreadyPending, ClickConfirmation, ClickExecutor, ClickProposal, ConfirmError, Control,
    DesktopPoint,
};

const SEARCH: DesktopPoint = DesktopPoint { x: 45, y: 30 };
const MENU: DesktopPoint = DesktopPoint { x: 85, y: 30 };

fn search() -> Control {
    Control {
        window_id: 1,
        control_id: "search".into(),
    }
}

struct FakeDesktop {
    window_id: u64,
    search_at: Option<DesktopPoint>,
    attempts: Vec<DesktopPoint>,
    fail: bool,
}

impl FakeDesktop {
    fn files() -> Self {
        Self {
            window_id: 1,
            search_at: Some(SEARCH),
            attempts: Vec::new(),
            fail: false,
        }
    }
}

impl ClickExecutor for FakeDesktop {
    type Error = &'static str;

    fn control_at(&self, point: DesktopPoint) -> Option<Control> {
        let search_at = self.search_at?;
        let control_id = if point == search_at { "search" } else { "menu" };
        Some(Control {
            window_id: self.window_id,
            control_id: control_id.into(),
        })
    }

    fn click(&mut self, approved: ClickProposal) -> Result<(), Self::Error> {
        assert_eq!(approved.control, search());
        self.attempts.push(approved.point);
        if self.fail {
            return Err("Input unavailable");
        }
        Ok(())
    }
}

#[test]
fn confirmation_sends_only_the_reviewed_click_once() {
    let mut desktop = FakeDesktop::files();
    let mut confirmation = ClickConfirmation::default();
    let id = confirmation.propose(search(), SEARCH).unwrap();
    assert_eq!(confirmation.propose(search(), MENU), Err(AlreadyPending));
    let pending = confirmation.pending().unwrap();
    assert_eq!(pending.id, id);
    assert_eq!(pending.control, search());
    assert_eq!(pending.point, SEARCH);

    confirmation.confirm(id, &mut desktop).unwrap();
    assert!(confirmation.pending().is_none());
    assert_eq!(
        confirmation.confirm(id, &mut desktop),
        Err(ConfirmError::StaleProposal)
    );
    assert_eq!(desktop.attempts, [SEARCH]);
}

#[test]
fn late_confirmation_and_cancellation_cannot_affect_a_repeated_request() {
    let mut desktop = FakeDesktop::files();
    let mut confirmation = ClickConfirmation::default();
    let cancelled = confirmation.propose(search(), SEARCH).unwrap();
    assert!(confirmation.cancel(cancelled));
    let current = confirmation.propose(search(), SEARCH).unwrap();
    assert!(!confirmation.cancel(cancelled));
    assert_eq!(
        confirmation.confirm(cancelled, &mut desktop),
        Err(ConfirmError::StaleProposal)
    );
    assert!(desktop.attempts.is_empty());
    confirmation.confirm(current, &mut desktop).unwrap();
    assert_eq!(desktop.attempts, [SEARCH]);
}

#[test]
fn approval_cannot_cross_conversations() {
    let mut desktop = FakeDesktop::files();
    let mut first = ClickConfirmation::default();
    let mut second = ClickConfirmation::default();
    let id = first.propose(search(), SEARCH).unwrap();
    second.propose(search(), SEARCH).unwrap();
    assert_eq!(
        second.confirm(id, &mut desktop),
        Err(ConfirmError::StaleProposal)
    );
    assert!(desktop.attempts.is_empty());
}

#[test]
fn moved_missing_or_replaced_targets_require_a_new_proposal() {
    for (window_id, search_at) in [(1, Some(MENU)), (1, None), (2, Some(SEARCH))] {
        let mut confirmation = ClickConfirmation::default();
        let id = confirmation.propose(search(), SEARCH).unwrap();
        let mut desktop = FakeDesktop::files();
        desktop.window_id = window_id;
        desktop.search_at = search_at;
        assert_eq!(
            confirmation.confirm(id, &mut desktop),
            Err(ConfirmError::TargetChanged)
        );
        assert!(confirmation.pending().is_none());
        assert!(desktop.attempts.is_empty());
    }
}

#[test]
fn failed_execution_consumes_approval() {
    let mut desktop = FakeDesktop::files();
    let mut confirmation = ClickConfirmation::default();
    let id = confirmation.propose(search(), SEARCH).unwrap();
    desktop.fail = true;
    assert_eq!(
        confirmation.confirm(id, &mut desktop),
        Err(ConfirmError::ExecutionFailed("Input unavailable"))
    );
    desktop.fail = false;
    assert_eq!(
        confirmation.confirm(id, &mut desktop),
        Err(ConfirmError::StaleProposal)
    );
    assert_eq!(desktop.attempts, [SEARCH]);
}
