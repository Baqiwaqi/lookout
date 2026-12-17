use lookout_observation::X11Frame;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub(crate) const DURATION: Duration = Duration::from_secs(600);
const MAX_AGE: Duration = Duration::from_secs(3);

pub struct LiveScreen<T = X11Frame>(Mutex<Option<Session<T>>>);

struct Session<T> {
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
    pub(crate) fn begin(&self, id: u32, now: Instant) -> Option<watch::Receiver<()>> {
        let mut active = self.0.lock().unwrap();
        if active.is_some() {
            return None;
        }
        let (lifetime, receiver) = watch::channel(());
        *active = Some(Session {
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

    pub(crate) fn snapshot(&self, id: u32, now: Instant) -> Option<(T, watch::Receiver<()>)> {
        let active = self.0.lock().unwrap();
        let session = active.as_ref().filter(|s| s.id == id && now < s.expires)?;
        let (taken, frame) = session.latest.as_ref()?;
        (now.duration_since(*taken) < MAX_AGE)
            .then(|| (frame.clone(), session.lifetime.subscribe()))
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
        assert!(live.snapshot(1, now).is_none());
        let worker = live.begin(1, now).unwrap();
        assert!(live.begin(2, now).is_none());
        assert!(live.snapshot(1, now).is_none());
        assert!(live.update(1, now, "first"));
        let (first, turn) = live.snapshot(1, now).unwrap();
        assert!(live.update(1, now, "second"));
        assert_eq!(first, "first");
        assert_eq!(live.snapshot(1, now).unwrap().0, "second");
        live.stop(Some(1));
        assert!(worker.has_changed().is_err());
        assert!(turn.has_changed().is_err());
        assert!(live.snapshot(1, now).is_none());
        live.begin(2, now).unwrap();
        assert!(!live.update(1, now, "late"));
        live.stop(Some(1));
        assert!(live.snapshot(2, now).is_none());
        assert!(live.update(2, now, "new"));
        assert!(live.snapshot(1, now).is_none());
        assert_eq!(live.snapshot(2, now).unwrap().0, "new");
    }

    #[test]
    fn stale_frames_and_expired_permissions_are_never_used() {
        let live = LiveScreen::default();
        let now = Instant::now();
        live.begin(1, now).unwrap();
        live.update(1, now, 1);
        assert!(live.snapshot(1, now + MAX_AGE).is_none());
        live.update(1, now + DURATION - Duration::from_millis(1), 2);
        assert!(live.snapshot(1, now + DURATION).is_none());
        assert!(!live.update(1, now + DURATION, 3));
        live.stop(None);
        assert!(live.snapshot(1, now).is_none());
    }
}
