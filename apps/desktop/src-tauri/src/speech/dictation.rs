use std::sync::Mutex;
use tokio::sync::watch;

struct Hold {
    id: u32,
    released: watch::Sender<bool>,
}

#[derive(Default)]
pub struct Dictation(Mutex<Option<Hold>>);

impl Dictation {
    pub(crate) fn start(&self, id: u32) -> Result<watch::Receiver<bool>, &'static str> {
        let mut active = self.0.lock().unwrap();
        if active.is_some() {
            return Err("Dictation already in progress.");
        }
        let (released, receiver) = watch::channel(false);
        *active = Some(Hold { id, released });
        Ok(receiver)
    }

    pub(crate) fn release(&self, id: u32) {
        if let Some(hold) = &*self.0.lock().unwrap()
            && hold.id == id
        {
            let already_released = *hold.released.borrow();
            if !already_released {
                let _ = hold.released.send(true);
            }
        }
    }

    pub(crate) fn remove(&self, id: u32) -> bool {
        self.0
            .lock()
            .unwrap()
            .take_if(|hold| hold.id == id)
            .is_some()
    }

    pub fn cancel(&self) {
        self.0.lock().unwrap().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_hold_can_release_the_microphone_once() {
        let dictation = Dictation::default();
        let mut held = dictation.start(1).unwrap();
        assert!(dictation.start(2).is_err());
        dictation.release(2);
        assert!(!held.has_changed().unwrap());

        dictation.release(1);
        assert!(*held.borrow_and_update());
        dictation.release(1);
        assert!(!held.has_changed().unwrap());
        assert!(dictation.remove(1));
    }

    #[test]
    fn cancellation_interrupts_recording_or_transcription_and_ignores_late_results() {
        let dictation = Dictation::default();
        let recording = dictation.start(1).unwrap();
        dictation.cancel();
        assert!(recording.has_changed().is_err());

        let mut transcribing = dictation.start(2).unwrap();
        assert!(!dictation.remove(1));
        dictation.release(2);
        assert!(*transcribing.borrow_and_update());
        assert!(dictation.remove(2));
        assert!(transcribing.has_changed().is_err());
    }
}
