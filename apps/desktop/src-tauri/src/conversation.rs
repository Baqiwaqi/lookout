use lookout::{Capture, Frame, Model, Point, Reply, Session, TurnEvent};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[derive(Default)]
pub struct Conversation(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    session: Session,
    active: Option<(u32, watch::Sender<()>)>,
}

pub(crate) struct Turn {
    local: bool,
    state: Arc<Mutex<State>>,
    session: Session,
    cancelled: watch::Receiver<()>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Highlight {
    pub input: Option<lookout::Input>,
    pub frame: Frame,
    pub point: Point,
}

impl Highlight {
    pub(crate) fn frame_size(&self) -> (u32, u32) {
        (self.frame.width, self.frame.height)
    }

    #[cfg(test)]
    fn preview(self) -> Option<String> {
        lookout_observation::marked_preview(self.frame, &self.point).ok()
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Answer {
        text: String,
        used_screen: bool,
        highlight: Option<Highlight>,
    },
    Cancelled,
    CaptureFailed,
    RequestFailed,
}

impl Conversation {
    pub(crate) fn start(&self, id: u32, local: bool) -> Option<Turn> {
        let mut state = self.0.lock().unwrap();
        if state.active.is_some() {
            return None;
        }
        let (cancel, cancelled) = watch::channel(());
        state.active = Some((id, cancel));
        Some(Turn {
            state: self.0.clone(),
            local,
            session: if local {
                Session::default()
            } else {
                std::mem::take(&mut state.session)
            },
            cancelled,
        })
    }

    pub fn cancel(&self, id: Option<u32>) {
        let state = self.0.lock().unwrap();
        if let Some((current, cancel)) = &state.active
            && id.is_none_or(|id| id == *current)
        {
            let _ = cancel.send(());
        }
    }
}

impl Turn {
    pub(crate) async fn ask(
        mut self,
        model: &impl Model,
        source: Option<&impl Capture>,
        question: &str,
    ) -> Outcome {
        let mut capturing = false;
        let mut used_screen = false;
        let turn = self
            .session
            .ask(model, source, question, |event| match event {
                TurnEvent::Capturing => capturing = true,
                TurnEvent::AskingModel { with_image: true } => {
                    capturing = false;
                    used_screen = true;
                }
                _ => {}
            });
        tokio::select! {
            biased;
            _ = self.cancelled.changed() => Outcome::Cancelled,
            result = turn => match result {
                Ok(Reply::Answer(text) | Reply::Stuck(text)) => {
                    Outcome::Answer {text, used_screen, highlight: None}
                }
                Ok(Reply::Highlight { frame, point, text, input }) => Outcome::Answer {
                    text,
                    used_screen,
                    highlight: Some(Highlight { frame, point, input }),
                },
                Err(_) if capturing => Outcome::CaptureFailed,
                Err(_) => Outcome::RequestFailed,
            },
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap();
        if !self.local {
            state.session = std::mem::take(&mut self.session);
        }
        state.active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use lookout::{Decision, Exchange, Frame, Point, Step, View};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Screen(AtomicUsize);

    impl Capture for Screen {
        async fn capture(&self) -> Result<Frame> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Frame {
                png: include_bytes!("../../../../evaluations/scenarios/find-search/screenshot.png")
                    .to_vec(),
                width: 900,
                height: 560,
            })
        }
    }

    struct Assistant;

    impl Model for Assistant {
        async fn decide(
            &self,
            history: &[Exchange],
            question: &str,
            _: &[Step],
            view: View<'_>,
        ) -> Result<Decision> {
            match (question, view) {
                ("Search", View::Available) => Ok(Decision::Observe),
                ("Search", View::Observed(_)) => {
                    Ok(Decision::Point(Point { x: 2, y: 3 }, "Top right".into()))
                }
                ("Follow up", View::Disabled) => {
                    assert_eq!(history.len(), 1);
                    assert_eq!(history[0].answer, "Top right");
                    Ok(Decision::Answer("Done".into()))
                }
                ("General", View::Available) => Ok(Decision::Answer("No image needed".into())),
                ("Observe anyway", View::Disabled) => Ok(Decision::Observe),
                ("Wait", View::Available) => std::future::pending().await,
                _ => panic!("Unexpected request for {question}"),
            }
        }
    }

    #[tokio::test]
    async fn screen_access_ends_after_one_question_and_only_text_survives() {
        let chat = Conversation::default();
        let screen = Screen::default();
        let outcome = chat
            .start(1, false)
            .unwrap()
            .ask(&Assistant, Some(&screen), "Search")
            .await;
        let Outcome::Answer {
            text,
            used_screen: true,
            highlight: Some(highlight),
        } = outcome
        else {
            panic!("Expected highlight outcome");
        };
        assert_eq!(text, "Top right");
        assert_eq!(highlight.point, Point { x: 2, y: 3 });
        assert_eq!(highlight.frame_size(), (900, 560));
        assert!(highlight.preview().unwrap().starts_with("iVBOR"));
        assert_eq!(screen.0.load(Ordering::Relaxed), 1);

        let outcome = chat
            .start(2, false)
            .unwrap()
            .ask(&Assistant, None::<&Screen>, "Observe anyway")
            .await;
        assert_eq!(outcome, Outcome::RequestFailed);
        let outcome = chat
            .start(3, false)
            .unwrap()
            .ask(&Assistant, None::<&Screen>, "Follow up")
            .await;
        assert_eq!(
            outcome,
            Outcome::Answer {
                text: "Done".into(),
                used_screen: false,
                highlight: None
            }
        );
    }

    #[tokio::test]
    async fn local_questions_neither_receive_nor_change_agent_history() {
        let chat = Conversation::default();
        let screen = Screen::default();
        chat.start(1, false)
            .unwrap()
            .ask(&Assistant, Some(&screen), "Search")
            .await;
        let local = chat.start(2, true).unwrap();
        assert!(local.session.history().is_empty());
        local.ask(&Assistant, Some(&screen), "General").await;
        let remote = chat.start(3, false).unwrap();
        assert_eq!(remote.session.history().len(), 1);
        assert_eq!(remote.session.history()[0].question, "Search");
    }

    #[tokio::test]
    async fn consent_alone_does_not_capture() {
        let chat = Conversation::default();
        let screen = Screen::default();
        let outcome = chat
            .start(1, false)
            .unwrap()
            .ask(&Assistant, Some(&screen), "General")
            .await;
        assert_eq!(
            outcome,
            Outcome::Answer {
                text: "No image needed".into(),
                used_screen: false,
                highlight: None
            }
        );
        assert_eq!(screen.0.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn stop_targets_only_the_pending_turn_and_preserves_prior_history() {
        let chat = Conversation::default();
        let screen = Screen::default();
        chat.start(1, false)
            .unwrap()
            .ask(&Assistant, Some(&screen), "Search")
            .await;
        let turn = chat.start(2, false).unwrap();
        let (outcome, ()) = tokio::join!(biased; turn.ask(&Assistant, Some(&screen), "Wait"), async {
            assert!(chat.start(3, false).is_none());
            chat.cancel(Some(2));
            assert!(chat.start(3, false).is_none());
        });
        assert_eq!(outcome, Outcome::Cancelled);
        let next = chat.start(3, false).unwrap();
        chat.cancel(Some(2));
        let outcome = next.ask(&Assistant, None::<&Screen>, "Follow up").await;
        assert_eq!(
            outcome,
            Outcome::Answer {
                text: "Done".into(),
                used_screen: false,
                highlight: None
            }
        );
    }
}
