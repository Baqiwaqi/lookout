use anyhow::Result;
use lookout::{TurnEvent::*, *};
use std::{
    future::pending,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Waker},
};

const TEXT: TurnEvent = AskingModel { with_image: false };
const IMAGE: TurnEvent = AskingModel { with_image: true };

struct Screen(AtomicUsize);

impl Capture for Screen {
    async fn capture(&self) -> Result<Frame> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Frame {
            png: vec![],
            width: 100,
            height: 50,
        })
    }
}

struct Script(fn(View<'_>) -> Decision);

impl Model for Script {
    async fn decide(
        &self,
        _: &[Exchange],
        _: &str,
        _: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        Ok(self.0(view))
    }
}

struct Waiting {
    expected_history: Vec<Exchange>,
}

impl Model for Waiting {
    async fn decide(
        &self,
        history: &[Exchange],
        _: &str,
        _: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        assert_eq!(history, self.expected_history);
        match view {
            View::Available => Ok(Decision::Observe),
            _ => pending().await,
        }
    }
}

impl Capture for Waiting {
    async fn capture(&self) -> Result<Frame> {
        pending().await
    }
}

fn cancel_pending(turn: impl Future<Output = Result<Reply>>) {
    let mut turn = std::pin::pin!(turn);
    assert!(
        turn.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
}

#[tokio::test]
async fn no_capture_even_when_available_for_text() {
    let screen = Screen(AtomicUsize::new(0));
    let model = Script(|_| Decision::Answer("Hallo".into()));
    assert!(matches!(
        ask(&model, Some(&screen), "Hoi").await,
        Ok(Reply::Answer(_))
    ));
    assert_eq!(screen.0.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn model_cannot_grant_itself_access() {
    let model = Script(|_| Decision::Observe);
    assert!(ask(&model, None::<&Screen>, "look").await.is_err());
}

#[tokio::test]
async fn repeated_observation_stops_turn() {
    let screen = Screen(AtomicUsize::new(0));
    assert!(
        ask(&Script(|_| Decision::Observe), Some(&screen), "look")
            .await
            .is_err()
    );
    assert_eq!(screen.0.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn point_requires_a_frame_and_valid_coordinates() {
    let screen = Screen(AtomicUsize::new(0));
    let early = Script(|_| Decision::Point(Point { x: 1, y: 1 }, "here".into()));
    let outside = Script(|view| match view {
        View::Observed(_) => Decision::Point(Point { x: 100, y: 49 }, "here".into()),
        _ => Decision::Observe,
    });
    for model in [early, outside] {
        assert!(ask(&model, Some(&screen), "where").await.is_err());
    }
}

#[tokio::test]
async fn only_completed_turns_enter_history_and_permission_expires() -> Result<()> {
    let mut session = Session::default();
    let mut events = Vec::new();
    let screen = Screen(AtomicUsize::new(0));
    let point = Script(|view| match view {
        View::Available => Decision::Observe,
        View::Observed(_) => Decision::Point(Point { x: 2, y: 3 }, "top left".into()),
        View::Disabled => panic!("expected access for this turn"),
    });
    session
        .ask(&point, Some(&screen), "where?", |event| events.push(event))
        .await?;
    assert_eq!(events, [Started, TEXT, Capturing, IMAGE, Completed]);

    events.clear();
    let denied = Script(|view| {
        assert!(matches!(view, View::Disabled));
        Decision::Observe
    });
    let result = session
        .ask(&denied, None::<&Screen>, "again?", |event| {
            events.push(event)
        })
        .await;
    assert!(result.is_err());
    assert_eq!(events, [Started, TEXT, Failed]);
    assert_eq!(screen.0.load(Ordering::Relaxed), 1);
    assert_eq!(
        session.history(),
        &[Exchange {
            question: "where?".into(),
            answer: "top left".into(),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn history_keeps_whole_recent_exchanges_within_both_limits() -> Result<()> {
    let mut session = Session::default();
    let model = Script(|_| Decision::Answer("ok".into()));
    for i in 0..10 {
        session
            .ask(&model, None::<&Screen>, &i.to_string(), |_| {})
            .await?;
    }
    let questions: Vec<_> = session
        .history()
        .iter()
        .map(|pair| pair.question.as_str())
        .collect();
    assert_eq!(questions, ["2", "3", "4", "5", "6", "7", "8", "9"]);

    let large = "é".repeat(8191);
    session.ask(&model, None::<&Screen>, &large, |_| {}).await?;
    assert_eq!(session.history().len(), 1);
    assert_eq!(session.history()[0].question, large);
    let oversized = Script(|_| Decision::Answer("x".repeat(16 * 1024)));
    session
        .ask(&oversized, None::<&Screen>, "big", |_| {})
        .await?;
    assert!(session.history().is_empty());
    Ok(())
}

#[tokio::test]
async fn cancelling_at_either_model_call_or_capture_preserves_the_session() -> Result<()> {
    let mut session = Session::default();
    let model = Script(|_| Decision::Answer("ok".into()));
    session
        .ask(&model, None::<&Screen>, "first", |_| {})
        .await?;
    let waiting = Waiting {
        expected_history: vec![Exchange {
            question: "first".into(),
            answer: "ok".into(),
        }],
    };
    let mut events = Vec::new();
    cancel_pending(session.ask(&waiting, None::<&Screen>, "text", |event| {
        events.push(event)
    }));
    assert_eq!(events, [Started, TEXT, Cancelled]);

    events.clear();
    cancel_pending(session.ask(&waiting, Some(&waiting), "capture", |event| {
        events.push(event)
    }));
    assert_eq!(events, [Started, TEXT, Capturing, Cancelled]);

    events.clear();
    let screen = Screen(AtomicUsize::new(0));
    cancel_pending(session.ask(&waiting, Some(&screen), "image", |event| events.push(event)));
    assert_eq!(events, [Started, TEXT, Capturing, IMAGE, Cancelled]);
    assert_eq!(session.history(), waiting.expected_history);

    events.clear();
    session
        .ask(&model, None::<&Screen>, "next", |event| events.push(event))
        .await?;
    assert_eq!(events, [Started, TEXT, Completed]);
    assert_eq!(session.history().len(), 2);
    Ok(())
}

#[tokio::test]
async fn proposals_need_an_observed_target_and_current_literal_text() -> Result<()> {
    let source = Screen(AtomicUsize::new(0));
    let input = Script(|view| match view {
        View::Observed(_) => Decision::Propose(
            Point { x: 2, y: 3 },
            "Zoekveld".into(),
            Input::Type("Hé 👋".into()),
        ),
        _ => Decision::Observe,
    });
    let mut session = Session::default();
    let reply = session
        .ask(&input, Some(&source), "Typ Hé 👋 in het zoekveld", |_| {})
        .await?;
    assert!(
        matches!(reply, Reply::Highlight { input: Some(Input::Type(value)), .. } if value == "Hé 👋")
    );
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
    assert_eq!(session.history()[0].answer, "Zoekveld");
    assert!(
        session
            .ask(&input, Some(&source), "Typ iets anders", |_| {})
            .await
            .is_err()
    );
    assert_eq!(session.history().len(), 1);
    Ok(())
}

#[tokio::test]
async fn rejects_ungrounded_clicks_and_multiline_input() {
    let source = Screen(AtomicUsize::new(0));
    let early = Script(|_| Decision::Propose(Point { x: 2, y: 3 }, "Click".into(), Input::Click));
    let outside = Script(|view| match view {
        View::Observed(_) => Decision::Propose(Point { x: 2, y: 50 }, "Click".into(), Input::Click),
        _ => Decision::Observe,
    });
    let multiline = Script(|view| match view {
        View::Observed(_) => Decision::Propose(
            Point { x: 2, y: 3 },
            "Text".into(),
            Input::Type("one\ntwo".into()),
        ),
        _ => Decision::Observe,
    });
    for model in [early, outside, multiline] {
        assert!(ask(&model, Some(&source), "Type one\ntwo").await.is_err());
    }
}

#[tokio::test]
async fn enter_needs_an_observed_target_inside_the_frame() -> Result<()> {
    let source = Screen(AtomicUsize::new(0));
    let early = Script(|_| Decision::Propose(Point { x: 2, y: 3 }, "Search".into(), Input::Enter));
    let outside = Script(|view| match view {
        View::Observed(_) => {
            Decision::Propose(Point { x: 100, y: 3 }, "Search".into(), Input::Enter)
        }
        _ => Decision::Observe,
    });
    let unlabelled = Script(|view| match view {
        View::Observed(_) => Decision::Propose(Point { x: 2, y: 3 }, " ".into(), Input::Enter),
        _ => Decision::Observe,
    });
    for model in [early, outside, unlabelled] {
        assert!(ask(&model, Some(&source), "Press Enter").await.is_err());
    }
    let inside = Script(|view| match view {
        View::Observed(_) => {
            Decision::Propose(Point { x: 99, y: 49 }, "Search".into(), Input::Enter)
        }
        _ => Decision::Observe,
    });
    let reply = ask(&inside, Some(&source), "Press Enter").await?;
    assert!(matches!(
        reply,
        Reply::Highlight {
            input: Some(Input::Enter),
            ..
        }
    ));
    Ok(())
}

#[tokio::test]
async fn stuck_needs_a_reason_and_is_remembered() -> Result<()> {
    let mut session = Session::default();
    let empty = Script(|_| Decision::Stuck(" ".into()));
    assert!(
        session
            .ask(&empty, None::<&Screen>, "help", |_| {})
            .await
            .is_err()
    );
    let stuck = Script(|_| Decision::Stuck("No route".into()));
    let reply = session.ask(&stuck, None::<&Screen>, "help", |_| {}).await?;
    assert_eq!(reply, Reply::Stuck("No route".into()));
    assert_eq!(
        session.history(),
        &[Exchange {
            question: "help".into(),
            answer: "No route".into(),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn opening_an_application_outside_a_task_fails_the_turn() {
    let source = Screen(AtomicUsize::new(0));
    let open = Script(|_| Decision::Open("Chrome".into()));
    let mut session = Session::default();
    let error = session
        .ask(&open, Some(&source), "Open Chrome", |_| {})
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "Opening an application requires a task");
    assert!(session.history().is_empty());
    assert!(ask(&open, Some(&source), "Open Chrome").await.is_err());
}
