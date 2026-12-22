use lookout_inference::CodexTurn;
use lookout_observation::X11Frame;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

pub(crate) const DURATION: Duration = Duration::from_secs(1800);
pub(crate) const SETTLE: Duration = Duration::from_secs(2);
pub(crate) const OPEN_SETTLE: Duration = Duration::from_secs(4);
const MAX_AGE: Duration = Duration::from_secs(3);

pub struct LiveScreen<T = X11Frame>(Mutex<Option<Session<T>>>);

impl<T> Default for LiveScreen<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Clone> LiveScreen<T> {
    pub(crate) fn begin(
        &self,
        id: u32,
        now: Instant,
        direct: Option<mpsc::Receiver<CodexTurn>>,
        steps: StepConsent,
    ) -> Option<watch::Receiver<()>> {
        let mut active = self.0.lock().unwrap();
        if active.is_some() {
            return None;
        }
        let (lifetime, receiver) = watch::channel(());
        *active = Some(Session {
            direct,
            steps,
            id,
            expires: now + DURATION,
            latest: None,
            share_after: Some(now),
            lifetime,
        });
        Some(receiver)
    }

    pub(crate) fn steps(&self) -> StepConsent {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .map_or(StepConsent::AskEach, |session| session.steps)
    }

    pub(crate) fn update(&self, id: u32, taken: Instant, frame: T) -> bool {
        let mut active = self.0.lock().unwrap();
        let Some(session) = active.as_mut().filter(|s| s.id == id && taken < s.expires) else {
            return false;
        };
        session.latest = Some((taken, frame));
        true
    }

    pub(crate) fn latest(&self, id: u32, now: Instant) -> Option<T> {
        self.0.lock().unwrap().as_ref()?.current_frame(id, now)
    }

    pub(crate) fn during_input<R>(
        &self,
        input: impl FnOnce() -> R,
        settle: impl FnOnce(&R) -> Duration,
    ) -> R {
        if let Some(session) = self.0.lock().unwrap().as_mut() {
            session.share_after = None;
        }
        let result = input();
        let settle = settle(&result);
        if let Some(session) = self.0.lock().unwrap().as_mut() {
            session.share_after = Some(Instant::now() + settle);
        }
        result
    }

    pub(crate) fn next_frame(&self, id: u32, now: Instant) -> Option<T> {
        self.0.lock().unwrap().as_ref()?.settled_frame(id, now)
    }

    pub(crate) fn snapshot(&self, id: u32, now: Instant) -> Option<Snapshot<T>> {
        let mut active = self.0.lock().unwrap();
        let session = active.as_mut()?;
        Some(Snapshot {
            frame: session.settled_frame(id, now)?,
            revoked: session.lifetime.subscribe(),
            direct: session
                .direct
                .as_mut()
                .map(|queue| queue.try_recv().unwrap_or_else(|_| CodexTurn::direct())),
        })
    }

    pub fn stop(&self, id: Option<u32>) {
        self.0
            .lock()
            .unwrap()
            .take_if(|s| id.is_none_or(|id| id == s.id));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Delivery {
    OnRequest,
    WithQuestion,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StepConsent {
    AskEach,
    AllowAll,
}

pub(crate) struct Snapshot<T> {
    pub frame: T,
    pub revoked: watch::Receiver<()>,
    pub direct: Option<CodexTurn>,
}

struct Session<T> {
    direct: Option<mpsc::Receiver<CodexTurn>>,
    steps: StepConsent,
    id: u32,
    expires: Instant,
    latest: Option<(Instant, T)>,
    share_after: Option<Instant>,
    lifetime: watch::Sender<()>,
}

impl<T: Clone> Session<T> {
    fn current_frame(&self, id: u32, now: Instant) -> Option<T> {
        let (taken, frame) = self.latest.as_ref()?;
        (self.id == id && now < self.expires && now.duration_since(*taken) < MAX_AGE)
            .then(|| frame.clone())
    }

    fn settled_frame(&self, id: u32, now: Instant) -> Option<T> {
        if self.latest.as_ref()?.0 < self.share_after? {
            return None;
        }
        self.current_frame(id, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_question_pins_the_latest_frame_until_stop_revokes_the_turn() {
        let live = LiveScreen::default();
        let now = Instant::now();
        assert!(live.snapshot(1, now).is_none());
        let (sender, queue) = mpsc::channel(1);
        sender.try_send(CodexTurn::direct()).unwrap();
        let worker = live
            .begin(1, now, Some(queue), StepConsent::AskEach)
            .unwrap();
        assert!(live.begin(2, now, None, StepConsent::AskEach).is_none());
        assert!(live.snapshot(1, now).is_none());
        assert!(live.update(1, now, "first"));
        assert_eq!(live.latest(1, now), Some("first"));
        assert_eq!(sender.capacity(), 0);
        let first = live.snapshot(1, now).unwrap();
        assert!(first.direct.is_some());
        assert_eq!(sender.capacity(), 1);
        sender.try_send(CodexTurn::direct()).unwrap();
        assert!(live.update(1, now, "second"));
        assert_eq!(first.frame, "first");
        assert_eq!(live.latest(1, now), Some("second"));
        assert_eq!(live.snapshot(1, now).unwrap().frame, "second");
        live.stop(Some(1));
        assert!(live.latest(1, now).is_none());
        assert!(worker.has_changed().is_err());
        assert!(sender.is_closed());
        assert!(first.revoked.has_changed().is_err());
        assert!(live.snapshot(1, now).is_none());
        live.begin(2, now, None, StepConsent::AskEach).unwrap();
        assert!(!live.update(1, now, "late"));
        live.stop(Some(1));
        assert!(live.snapshot(2, now).is_none());
        assert!(live.update(2, now, "new"));
        assert!(live.snapshot(1, now).is_none());
        assert_eq!(live.snapshot(2, now).unwrap().frame, "new");
        assert!(live.snapshot(2, now).unwrap().direct.is_none());
    }

    #[test]
    fn cancelled_input_and_late_captures_never_reach_the_next_question() {
        let live = LiveScreen::default();
        let now = Instant::now();
        live.begin(1, now, None, StepConsent::AskEach).unwrap();
        live.update(1, now, "desktop");
        let taken = live.during_input(
            || {
                assert!(live.snapshot(1, now).is_none());
                assert!(live.next_frame(1, now).is_none());
                let taken = Instant::now();
                live.update(1, taken, "private draft");
                assert!(live.snapshot(1, taken).is_none());
                taken
            },
            |_| Duration::ZERO,
        );
        live.update(1, taken, "late draft");
        assert!(live.snapshot(1, Instant::now()).is_none());
        assert!(live.next_frame(1, Instant::now()).is_none());
        let next = Instant::now();
        live.update(1, next, "desktop");
        assert_eq!(live.snapshot(1, next).unwrap().frame, "desktop");
        assert_eq!(live.next_frame(1, next), Some("desktop"));
    }

    #[test]
    fn frames_within_the_settle_delay_after_input_are_never_shared() {
        let live = LiveScreen::default();
        let now = Instant::now();
        live.begin(1, now, None, StepConsent::AskEach).unwrap();
        live.update(1, now, "before");
        let sent = live.during_input(
            || {
                live.update(1, Instant::now(), "during");
                assert!(live.next_frame(1, Instant::now()).is_none());
                Instant::now()
            },
            |_| SETTLE,
        );
        let after = Instant::now();
        for taken in [after, sent + SETTLE - Duration::from_millis(1)] {
            live.update(1, taken, "settling");
            assert!(live.next_frame(1, taken).is_none());
            assert!(live.snapshot(1, taken).is_none());
        }
        let settled = after + SETTLE;
        live.update(1, settled, "settled");
        assert_eq!(live.next_frame(1, settled), Some("settled"));
        assert!(live.next_frame(2, settled).is_none());
        assert_eq!(live.snapshot(1, settled).unwrap().frame, "settled");
    }

    #[test]
    fn stale_frames_and_expired_permissions_are_never_used() {
        let live = LiveScreen::default();
        let now = Instant::now();
        live.begin(1, now, None, StepConsent::AskEach).unwrap();
        live.update(1, now, 1);
        assert!(live.snapshot(1, now + MAX_AGE).is_none());
        assert!(live.latest(1, now + MAX_AGE).is_none());
        live.update(1, now + DURATION - Duration::from_millis(1), 2);
        assert!(live.snapshot(1, now + DURATION).is_none());
        assert!(live.latest(1, now + DURATION).is_none());
        assert!(!live.update(1, now + DURATION, 3));
        live.stop(None);
        assert!(live.snapshot(1, now).is_none());
    }

    #[test]
    fn the_step_choice_lasts_only_as_long_as_its_session() {
        let live = LiveScreen::<&str>::default();
        let now = Instant::now();
        assert_eq!(live.steps(), StepConsent::AskEach);
        live.begin(1, now, None, StepConsent::AllowAll).unwrap();
        assert!(live.begin(2, now, None, StepConsent::AskEach).is_none());
        assert_eq!(live.steps(), StepConsent::AllowAll);
        live.stop(Some(1));
        assert_eq!(live.steps(), StepConsent::AskEach);
        live.begin(2, now, None, StepConsent::AskEach).unwrap();
        assert_eq!(live.steps(), StepConsent::AskEach);
    }
}
