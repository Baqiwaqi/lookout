use lookout::{Model, Screen, Session, Task, TurnEvent};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[derive(Default)]
pub struct Conversation(Arc<Mutex<State>>);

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

pub(crate) struct Turn {
    local: bool,
    state: Arc<Mutex<State>>,
    session: Session,
    cancelled: watch::Receiver<()>,
}

impl Turn {
    pub(crate) async fn run(
        mut self,
        model: &impl Model,
        screen: &mut impl Screen,
        question: &str,
    ) -> Outcome {
        let mut capturing = false;
        let mut used_screen = false;
        let mut cancelled = self.cancelled.clone();
        let stop = async move {
            let _ = cancelled.changed().await;
        };
        let task = self
            .session
            .run_task(model, screen, question, stop, |event| match event {
                TurnEvent::Capturing => capturing = true,
                TurnEvent::AskingModel { with_image: true } => {
                    capturing = false;
                    used_screen = true;
                }
                _ => {}
            })
            .await;
        Outcome {
            task,
            used_screen,
            capturing,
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

#[derive(Debug, PartialEq)]
pub(crate) struct Outcome {
    pub task: Task,
    pub used_screen: bool,
    pub capturing: bool,
}

#[derive(Default)]
struct State {
    session: Session,
    active: Option<(u32, watch::Sender<()>)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use lookout::{
        Capture, Decision, Ending, Exchange, Frame, Input, Point, Proposal, Reply, Step, StepKind,
        StepOutcome, View,
    };
    use std::{
        future::pending,
        sync::atomic::{AtomicUsize, Ordering},
    };
    use tokio::sync::oneshot;

    #[derive(Default)]
    struct Shot(AtomicUsize);

    impl Capture for Shot {
        async fn capture(&self) -> Result<Frame> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Frame {
                png: vec![],
                width: 900,
                height: 560,
            })
        }
    }

    #[derive(Default)]
    struct Desk {
        shot: Option<Shot>,
        proposals: Vec<Proposal>,
        hang_at: Option<usize>,
        reviewing: Option<oneshot::Sender<()>>,
    }

    impl Desk {
        fn shared() -> Self {
            Self {
                shot: Some(Shot::default()),
                ..Self::default()
            }
        }

        fn captures(&self) -> usize {
            self.shot
                .as_ref()
                .map_or(0, |shot| shot.0.load(Ordering::Relaxed))
        }
    }

    impl Screen for Desk {
        type Source = Shot;

        fn source(&self) -> Option<&Shot> {
            self.shot.as_ref()
        }

        async fn act(&mut self, proposal: Proposal) -> StepOutcome {
            self.proposals.push(proposal);
            if self.hang_at == Some(self.proposals.len()) {
                if let Some(reviewing) = self.reviewing.take() {
                    let _ = reviewing.send(());
                }
                pending::<()>().await;
            }
            StepOutcome::Executed
        }

        async fn open(&mut self, _: String) -> StepOutcome {
            StepOutcome::Stale
        }

        async fn refresh(&mut self) -> bool {
            self.shot.is_some()
        }
    }

    struct Assistant;

    impl Model for Assistant {
        async fn decide(
            &self,
            history: &[Exchange],
            question: &str,
            steps: &[Step],
            view: View<'_>,
        ) -> Result<Decision> {
            match (question, view) {
                ("Search" | "Send it", View::Available) => Ok(Decision::Observe),
                ("Search", View::Observed(_)) => {
                    Ok(Decision::Point(Point { x: 2, y: 3 }, "Top right".into()))
                }
                ("Send it", View::Observed(_)) if steps.len() < 2 => Ok(Decision::Propose(
                    Point { x: 2, y: 3 },
                    format!("Button {}", steps.len() + 1),
                    Input::Click,
                )),
                ("Send it", View::Observed(_)) => Ok(Decision::Answer("Sent".into())),
                ("Follow up", View::Disabled) => {
                    assert_eq!(history.len(), 1);
                    Ok(Decision::Answer(history[0].answer.clone()))
                }
                ("General", View::Available) => Ok(Decision::Answer("No image needed".into())),
                ("Observe anyway", View::Disabled) => Ok(Decision::Observe),
                ("Wait", View::Available) => pending().await,
                _ => panic!("Unexpected request for {question}"),
            }
        }
    }

    fn answer(text: &str) -> Task {
        Task {
            ending: Ending::Done,
            result: text.into(),
            reply: Some(Reply::Answer(text.into())),
            steps: vec![],
        }
    }

    fn executed(count: usize) -> Vec<Step> {
        (1..=count)
            .map(|number| Step {
                kind: StepKind::Input(Input::Click),
                text: format!("Button {number}"),
                outcome: StepOutcome::Executed,
            })
            .collect()
    }

    #[tokio::test]
    async fn screen_access_ends_after_one_question_and_only_text_survives() {
        let chat = Conversation::default();
        let mut desk = Desk::shared();
        let outcome = chat
            .start(1, false)
            .unwrap()
            .run(&Assistant, &mut desk, "Search")
            .await;
        assert!(outcome.used_screen);
        assert_eq!(outcome.task.ending, Ending::Done);
        assert_eq!(outcome.task.result, "Top right");
        let Some(Reply::Highlight {
            point, input: None, ..
        }) = outcome.task.reply
        else {
            panic!("Expected a highlight without input");
        };
        assert_eq!(point, Point { x: 2, y: 3 });
        assert_eq!(desk.captures(), 1);
        assert!(desk.proposals.is_empty());

        let outcome = chat
            .start(2, false)
            .unwrap()
            .run(&Assistant, &mut Desk::default(), "Observe anyway")
            .await;
        assert_eq!(outcome.task.ending, Ending::Failed);
        assert!(!outcome.capturing);
        let outcome = chat
            .start(3, false)
            .unwrap()
            .run(&Assistant, &mut Desk::default(), "Follow up")
            .await;
        assert_eq!(
            outcome,
            Outcome {
                task: answer("Top right"),
                used_screen: false,
                capturing: false,
            }
        );
    }

    #[tokio::test]
    async fn local_questions_neither_receive_nor_change_agent_history() {
        let chat = Conversation::default();
        chat.start(1, false)
            .unwrap()
            .run(&Assistant, &mut Desk::shared(), "Search")
            .await;
        let local = chat.start(2, true).unwrap();
        assert!(local.session.history().is_empty());
        local.run(&Assistant, &mut Desk::shared(), "General").await;
        let remote = chat.start(3, false).unwrap();
        assert_eq!(remote.session.history().len(), 1);
        assert_eq!(remote.session.history()[0].question, "Search");
    }

    #[tokio::test]
    async fn consent_alone_does_not_capture() {
        let chat = Conversation::default();
        let mut desk = Desk::shared();
        let outcome = chat
            .start(1, false)
            .unwrap()
            .run(&Assistant, &mut desk, "General")
            .await;
        assert_eq!(
            outcome,
            Outcome {
                task: answer("No image needed"),
                used_screen: false,
                capturing: false,
            }
        );
        assert_eq!(desk.captures(), 0);
    }

    #[tokio::test]
    async fn a_task_runs_its_steps_and_returns_the_history_to_the_conversation() {
        let chat = Conversation::default();
        let mut desk = Desk::shared();
        let outcome = chat
            .start(1, false)
            .unwrap()
            .run(&Assistant, &mut desk, "Send it")
            .await;
        assert_eq!(outcome.task.ending, Ending::Done);
        assert_eq!(outcome.task.result, "Sent");
        assert_eq!(outcome.task.steps, executed(2));
        assert!(outcome.used_screen);
        assert_eq!(desk.proposals.len(), 2);
        assert_eq!(desk.captures(), 3);
        let outcome = chat
            .start(2, false)
            .unwrap()
            .run(&Assistant, &mut Desk::default(), "Follow up")
            .await;
        assert_eq!(
            outcome.task.result,
            format!("Sent\n{}", lookout::describe(&executed(2)))
        );
    }

    #[tokio::test]
    async fn cancel_during_a_review_stops_the_task_and_keeps_the_steps_taken() {
        let chat = Conversation::default();
        let (reviewing, reviewed) = oneshot::channel();
        let mut desk = Desk {
            hang_at: Some(2),
            reviewing: Some(reviewing),
            ..Desk::shared()
        };
        let turn = chat.start(1, false).unwrap();
        let (outcome, ()) = tokio::join!(turn.run(&Assistant, &mut desk, "Send it"), async {
            reviewed.await.unwrap();
            assert!(chat.start(2, false).is_none());
            chat.cancel(Some(1));
        });
        assert_eq!(outcome.task.ending, Ending::Stopped);
        assert_eq!(outcome.task.steps, executed(1));
        assert_eq!(desk.proposals.len(), 2);
        let outcome = chat
            .start(2, false)
            .unwrap()
            .run(&Assistant, &mut Desk::default(), "Follow up")
            .await;
        assert_eq!(
            outcome.task.result,
            format!(
                "Stopped before the task finished.\n{}",
                lookout::describe(&executed(1))
            )
        );
    }

    #[tokio::test]
    async fn stop_targets_only_the_pending_turn_and_preserves_prior_history() {
        let chat = Conversation::default();
        chat.start(1, false)
            .unwrap()
            .run(&Assistant, &mut Desk::shared(), "Search")
            .await;
        let turn = chat.start(2, false).unwrap();
        let mut desk = Desk::shared();
        let (outcome, ()) = tokio::join!(biased; turn.run(&Assistant, &mut desk, "Wait"), async {
            assert!(chat.start(3, false).is_none());
            chat.cancel(Some(2));
            assert!(chat.start(3, false).is_none());
        });
        assert_eq!(outcome.task.ending, Ending::Stopped);
        assert!(outcome.task.steps.is_empty());
        let next = chat.start(3, false).unwrap();
        chat.cancel(Some(2));
        let outcome = next
            .run(&Assistant, &mut Desk::default(), "Follow up")
            .await;
        assert_eq!(outcome.task, answer("Top right"));
    }
}
