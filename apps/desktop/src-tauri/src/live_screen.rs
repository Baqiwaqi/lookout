use lookout_inference::CodexTurn;
use lookout_observation::X11Frame;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

pub(crate) const DURATION: Duration = Duration::from_secs(600);
const MAX_AGE: Duration = Duration::from_secs(3);

pub struct LiveScreen<T = X11Frame>(Mutex<Option<Session<T>>>);

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Local,
    Both,
    OnRequest,
    WithQuestion,
}

impl Delivery {
    fn allows(self, local: bool) -> bool {
        match self {
            Self::Local => local,
            Self::Both => true,
            Self::OnRequest | Self::WithQuestion => !local,
        }
    }
}

pub(crate) struct Snapshot<T> {
    pub frame: T,
    pub revoked: watch::Receiver<()>,
    pub direct: Option<CodexTurn>,
}

struct Session<T> {
    delivery: Delivery,
    direct: Option<mpsc::Receiver<CodexTurn>>,
    id: u32,
    expires: Instant,
    latest: Option<(Instant, T)>,
    lifetime: watch::Sender<()>,
}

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
        delivery: Delivery,
        direct: Option<mpsc::Receiver<CodexTurn>>,
    ) -> Option<watch::Receiver<()>> {
        let mut active = self.0.lock().unwrap();
        if active.is_some() {
            return None;
        }
        let (lifetime, receiver) = watch::channel(());
        *active = Some(Session {
            delivery,
            direct,
            id,
            expires: now + DURATION,
            latest: None,
            lifetime,
        });
        Some(receiver)
    }

    pub(crate) fn update(&self, id: u32, taken: Instant, frame: T) -> bool {
        let mut active = self.0.lock().unwrap();
        let Some(session) = active.as_mut().filter(|s| s.id == id && taken < s.expires) else {
            return false;
        };
        session.latest = Some((taken, frame));
        true
    }

    pub(crate) fn snapshot(&self, id: u32, now: Instant, local: bool) -> Option<Snapshot<T>> {
        let mut active = self.0.lock().unwrap();
        let session = active
            .as_mut()
            .filter(|s| s.id == id && s.delivery.allows(local) && now < s.expires)?;
        let (taken, frame) = session.latest.as_ref()?;
        (now.duration_since(*taken) < MAX_AGE).then(|| Snapshot {
            frame: frame.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_question_pins_the_latest_frame_until_stop_revokes_the_turn() {
        let live = LiveScreen::default();
        let now = Instant::now();
        assert!(live.snapshot(1, now, false).is_none());
        let (sender, queue) = mpsc::channel(1);
        sender.try_send(CodexTurn::direct()).unwrap();
        let worker = live
            .begin(1, now, Delivery::WithQuestion, Some(queue))
            .unwrap();
        assert!(live.begin(2, now, Delivery::OnRequest, None).is_none());
        assert!(live.snapshot(1, now, false).is_none());
        assert!(live.update(1, now, "first"));
        let first = live.snapshot(1, now, false).unwrap();
        assert!(first.direct.is_some());
        assert_eq!(sender.capacity(), 1);
        sender.try_send(CodexTurn::direct()).unwrap();
        assert!(live.update(1, now, "second"));
        assert_eq!(first.frame, "first");
        assert_eq!(live.snapshot(1, now, false).unwrap().frame, "second");
        live.stop(Some(1));
        assert!(worker.has_changed().is_err());
        assert!(sender.is_closed());
        assert!(first.revoked.has_changed().is_err());
        assert!(live.snapshot(1, now, false).is_none());
        live.begin(2, now, Delivery::OnRequest, None).unwrap();
        assert!(!live.update(1, now, "late"));
        live.stop(Some(1));
        assert!(live.snapshot(2, now, false).is_none());
        assert!(live.update(2, now, "new"));
        assert!(live.snapshot(1, now, false).is_none());
        assert_eq!(live.snapshot(2, now, false).unwrap().frame, "new");
        assert!(live.snapshot(2, now, false).unwrap().direct.is_none());
    }

    #[test]
    fn screen_permission_is_bound_to_the_selected_mode() {
        let live = LiveScreen::default();
        let now = Instant::now();
        for (delivery, local, agent) in [
            (Delivery::Local, true, false),
            (Delivery::Both, true, true),
            (Delivery::OnRequest, false, true),
            (Delivery::WithQuestion, false, true),
        ] {
            live.begin(1, now, delivery, None).unwrap();
            live.update(1, now, 42);
            assert_eq!(live.snapshot(1, now, true).is_some(), local);
            assert_eq!(live.snapshot(1, now, false).is_some(), agent);
            live.stop(None);
        }
    }

    #[test]
    fn stale_frames_and_expired_permissions_are_never_used() {
        let live = LiveScreen::default();
        let now = Instant::now();
        live.begin(1, now, Delivery::OnRequest, None).unwrap();
        live.update(1, now, 1);
        assert!(live.snapshot(1, now + MAX_AGE, false).is_none());
        live.update(1, now + DURATION - Duration::from_millis(1), 2);
        assert!(live.snapshot(1, now + DURATION, false).is_none());
        assert!(!live.update(1, now + DURATION, 3));
        live.stop(None);
        assert!(live.snapshot(1, now, false).is_none());
    }
}
