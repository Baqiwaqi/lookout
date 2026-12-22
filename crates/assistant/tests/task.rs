use anyhow::{Result, anyhow};
use lookout::{TurnEvent::*, *};
use std::{
    future::{Future, pending, poll_fn},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
};
use tokio::task::yield_now;

const TEXT: TurnEvent = AskingModel { with_image: false };
const IMAGE: TurnEvent = AskingModel { with_image: true };

struct Shot(AtomicUsize);

impl Capture for Shot {
    async fn capture(&self) -> Result<Frame> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(frame())
    }
}

fn frame() -> Frame {
    Frame {
        png: vec![],
        width: 100,
        height: 50,
    }
}

#[derive(Debug, PartialEq)]
enum Seen {
    Disabled,
    Available,
    Observed,
}

type Plan = fn(&[Step], View<'_>) -> Result<Decision>;

struct Planner {
    plan: Plan,
    seen: Mutex<Vec<(usize, Seen)>>,
    hang_at: Option<usize>,
    stop: Arc<AtomicBool>,
}

impl Planner {
    fn new(plan: Plan) -> Self {
        Self {
            plan,
            seen: Mutex::new(Vec::new()),
            hang_at: None,
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    fn seen(&self) -> Vec<(usize, Seen)> {
        std::mem::take(&mut self.seen.lock().unwrap())
    }
}

impl Model for Planner {
    async fn decide(
        &self,
        _: &[Exchange],
        _: &str,
        steps: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        let seen = match view {
            View::Disabled => Seen::Disabled,
            View::Available => Seen::Available,
            View::Observed(_) => Seen::Observed,
        };
        self.seen.lock().unwrap().push((steps.len(), seen));
        if self.hang_at == Some(steps.len()) {
            hang(&self.stop).await;
        }
        (self.plan)(steps, view)
    }
}

struct Desk {
    shot: Option<Shot>,
    outcomes: Vec<StepOutcome>,
    proposals: Vec<Proposal>,
    opened: Vec<String>,
    refreshes: usize,
    refresh: bool,
    hang_act: Option<usize>,
    stop_in_act: Option<usize>,
    hang_refresh: Option<usize>,
    stop: Arc<AtomicBool>,
}

impl Desk {
    fn new(outcomes: &[StepOutcome]) -> Self {
        Self {
            shot: Some(Shot(AtomicUsize::new(0))),
            outcomes: outcomes.iter().rev().copied().collect(),
            proposals: Vec::new(),
            opened: Vec::new(),
            refreshes: 0,
            refresh: true,
            hang_act: None,
            stop_in_act: None,
            hang_refresh: None,
            stop: Arc::new(AtomicBool::new(false)),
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
        if self.hang_act == Some(self.proposals.len()) {
            hang(&self.stop).await;
        }
        if self.stop_in_act == Some(self.proposals.len()) {
            fire(&self.stop).await;
        }
        self.outcomes.pop().unwrap_or(StepOutcome::Executed)
    }

    async fn open(&mut self, application: String) -> StepOutcome {
        self.opened.push(application);
        self.outcomes.pop().unwrap_or(StepOutcome::Executed)
    }

    async fn refresh(&mut self) -> bool {
        self.refreshes += 1;
        if self.hang_refresh == Some(self.refreshes) {
            hang(&self.stop).await;
        }
        self.refresh
    }
}

async fn fire(stop: &AtomicBool) {
    stop.store(true, Ordering::Relaxed);
    yield_now().await;
}

async fn hang(stop: &AtomicBool) {
    fire(stop).await;
    pending::<()>().await;
}

fn signal(stop: &Arc<AtomicBool>) -> impl Future<Output = ()> + Send + use<> {
    let stop = Arc::clone(stop);
    poll_fn(move |_| {
        if stop.load(Ordering::Relaxed) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
}

async fn run(
    session: &mut Session,
    model: &Planner,
    desk: &mut Desk,
    question: &str,
    stop: impl Future<Output = ()> + Send,
) -> (Task, Vec<TurnEvent>) {
    let mut events = Vec::new();
    let task = session
        .run_task(model, desk, question, stop, |event| events.push(event))
        .await;
    (task, events)
}

async fn run_without_stop(model: &Planner, desk: &mut Desk, question: &str) -> Task {
    let mut session = Session::default();
    run(&mut session, model, desk, question, pending()).await.0
}

fn click(steps: &[Step], view: View<'_>) -> Result<Decision> {
    Ok(match view {
        View::Available => Decision::Observe,
        View::Observed(_) => Decision::Propose(
            Point { x: 2, y: 3 },
            format!("Button {}", steps.len() + 1),
            Input::Click,
        ),
        View::Disabled => panic!("expected screen access"),
    })
}

fn click_three_then_answer(steps: &[Step], view: View<'_>) -> Result<Decision> {
    click_then_answer(3, steps, view)
}

fn click_four_then_answer(steps: &[Step], view: View<'_>) -> Result<Decision> {
    click_then_answer(4, steps, view)
}

fn click_then_answer(clicks: usize, steps: &[Step], view: View<'_>) -> Result<Decision> {
    if steps.len() == clicks {
        return Ok(Decision::Answer("Sent".into()));
    }
    click(steps, view)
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

fn exchange(question: &str, answer: String) -> Exchange {
    Exchange {
        question: question.into(),
        answer,
    }
}

#[tokio::test]
async fn continuation_captures_first_and_never_offers_available() {
    let model = Planner::new(click_three_then_answer);
    let mut desk = Desk::new(&[]);
    let mut session = Session::default();
    let (task, events) = run(&mut session, &model, &mut desk, "Send it", pending()).await;
    assert_eq!(task.ending, Ending::Done);
    assert_eq!(
        events,
        [
            Started, TEXT, Capturing, IMAGE, Capturing, IMAGE, Capturing, IMAGE, Capturing, IMAGE,
            Completed
        ]
    );
    assert_eq!(
        model.seen(),
        [
            (0, Seen::Available),
            (0, Seen::Observed),
            (1, Seen::Observed),
            (2, Seen::Observed),
            (3, Seen::Observed),
        ]
    );
    assert_eq!(desk.captures(), 4);
    assert_eq!(desk.refreshes, 3);
    assert_eq!(
        desk.proposals[0],
        Proposal {
            frame: frame(),
            point: Point { x: 2, y: 3 },
            exact: None,
            input: Input::Click,
            text: "Button 1".into(),
        }
    );
}

#[tokio::test]
async fn done_after_three_steps_saves_one_exchange() {
    let mut session = Session::default();
    let model = Planner::new(click_three_then_answer);
    let (task, _) = run(
        &mut session,
        &model,
        &mut Desk::new(&[]),
        "Send it",
        pending(),
    )
    .await;
    assert_eq!(
        task,
        Task {
            ending: Ending::Done,
            result: "Sent".into(),
            reply: Some(Reply::Answer("Sent".into())),
            steps: executed(3),
        }
    );
    assert_eq!(
        session.history(),
        [exchange(
            "Send it",
            format!("Sent\n{}", describe(&executed(3)))
        )]
    );
}

#[tokio::test]
async fn observe_on_a_continuation_fails_the_task() {
    let mut session = Session::default();
    let model = Planner::new(|steps, view| match (steps.len(), view) {
        (0, _) => click(steps, view),
        _ => Ok(Decision::Observe),
    });
    let mut desk = Desk::new(&[]);
    let (task, events) = run(&mut session, &model, &mut desk, "Send it", pending()).await;
    assert_eq!(task.ending, Ending::Failed);
    assert_eq!(task.result, "Repeated observation refused");
    assert_eq!(task.steps, executed(1));
    assert_eq!(
        events,
        [Started, TEXT, Capturing, IMAGE, Capturing, IMAGE, Failed]
    );
    assert_eq!(desk.captures(), 2);
    assert_eq!(
        session.history(),
        [exchange(
            "Send it",
            format!("Repeated observation refused\n{}", describe(&executed(1)))
        )]
    );
}

#[tokio::test]
async fn stuck_at_the_first_step_saves_only_the_reason() {
    let mut session = Session::default();
    let model = Planner::new(|_, _| Ok(Decision::Stuck("No search field".into())));
    let mut desk = Desk::new(&[]);
    let (task, events) = run(&mut session, &model, &mut desk, "Search", pending()).await;
    assert_eq!(
        task,
        Task {
            ending: Ending::Stuck,
            result: "No search field".into(),
            reply: Some(Reply::Stuck("No search field".into())),
            steps: vec![],
        }
    );
    assert_eq!(events, [Started, TEXT, Completed]);
    assert!(desk.proposals.is_empty());
    assert_eq!(
        session.history(),
        [exchange("Search", "No search field".into())]
    );
}

#[tokio::test]
async fn stuck_mid_task_saves_the_reason_and_the_steps() {
    let mut session = Session::default();
    let model = Planner::new(|steps, view| match steps.len() {
        0 => click(steps, view),
        _ => Ok(Decision::Stuck("No route".into())),
    });
    let (task, events) = run(
        &mut session,
        &model,
        &mut Desk::new(&[]),
        "Search",
        pending(),
    )
    .await;
    assert_eq!(task.ending, Ending::Stuck);
    assert_eq!(task.result, "No route");
    assert_eq!(task.steps, executed(1));
    assert_eq!(events.last(), Some(&Completed));
    assert_eq!(
        session.history(),
        [exchange(
            "Search",
            format!("No route\n{}", describe(&executed(1)))
        )]
    );
}

#[tokio::test]
async fn a_declined_step_ends_the_task_without_refreshing() {
    let mut session = Session::default();
    let model = Planner::new(click);
    let mut desk = Desk::new(&[StepOutcome::Declined]);
    let (task, events) = run(&mut session, &model, &mut desk, "Send it", pending()).await;
    assert_eq!(task.ending, Ending::Declined);
    assert_eq!(task.result, "The user did not confirm the last step.");
    assert_eq!(task.reply, None);
    assert_eq!(desk.proposals.len(), 1);
    assert_eq!(desk.refreshes, 0);
    assert_eq!(events.last(), Some(&Completed));
    assert_eq!(
        session.history()[0].answer,
        "The user did not confirm the last step.\nSteps already taken for this request, oldest first, with the result Lookout recorded:\n1. click \"Button 1\": declined by the user"
    );
}

#[tokio::test]
async fn the_budget_allows_exactly_twenty_five_steps() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    let task = run_without_stop(&model, &mut desk, "Keep going").await;
    assert_eq!(task.ending, Ending::Budget);
    assert_eq!(task.result, "Stopped after 25 steps.");
    assert_eq!(desk.proposals.len(), MAX_STEPS);
    assert_eq!(desk.refreshes, MAX_STEPS - 1);
    assert_eq!(task.steps, executed(25));
}

#[tokio::test]
async fn three_failed_steps_in_a_row_end_the_task() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[
        StepOutcome::Stale,
        StepOutcome::Unverified,
        StepOutcome::Stale,
    ]);
    let task = run_without_stop(&model, &mut desk, "Send it").await;
    assert_eq!(task.ending, Ending::Failures);
    assert_eq!(
        task.result,
        "Stopped after 3 steps in a row could not be completed."
    );
    assert_eq!(desk.proposals.len(), MAX_FAILED_STEPS);
    assert_eq!(desk.refreshes, 2);
}

#[tokio::test]
async fn a_success_resets_the_failure_count() {
    let model = Planner::new(click_four_then_answer);
    let mut desk = Desk::new(&[
        StepOutcome::Stale,
        StepOutcome::Executed,
        StepOutcome::Stale,
        StepOutcome::Unverified,
    ]);
    let task = run_without_stop(&model, &mut desk, "Send it").await;
    assert_eq!(task.ending, Ending::Done);
    let outcomes: Vec<_> = task.steps.iter().map(|step| step.outcome).collect();
    assert_eq!(
        outcomes,
        [
            StepOutcome::Stale,
            StepOutcome::Executed,
            StepOutcome::Stale,
            StepOutcome::Unverified
        ]
    );
}

#[tokio::test]
async fn no_fresh_screen_pauses_the_task() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    desk.refresh = false;
    let mut session = Session::default();
    let (task, events) = run(&mut session, &model, &mut desk, "Send it", pending()).await;
    assert_eq!(task.ending, Ending::NoScreen);
    assert_eq!(
        task.result,
        "Paused because Lookout could not see the screen after the last step."
    );
    assert_eq!(task.steps, executed(1));
    assert_eq!(desk.refreshes, 1);
    assert_eq!(events.last(), Some(&Completed));
}

fn type_line(value: String, view: View<'_>) -> Result<Decision> {
    if matches!(view, View::Available) {
        return Ok(Decision::Observe);
    }
    Ok(Decision::Propose(
        Point { x: 2, y: 3 },
        "Subject".into(),
        Input::Type(value),
    ))
}

#[tokio::test]
async fn typed_text_may_be_written_by_the_model_up_to_five_hundred_characters() {
    let valid: [Plan; 2] = [
        |_, view| type_line("Lookout test message".into(), view),
        |_, view| type_line("a".repeat(500), view),
    ];
    let mut desk = Desk::new(&[StepOutcome::Declined, StepOutcome::Declined]);
    for plan in valid {
        let task = run_without_stop(
            &Planner::new(plan),
            &mut desk,
            "Send a test email to myself",
        )
        .await;
        assert_eq!(task.ending, Ending::Declined);
    }
    let typed: Vec<_> = desk
        .proposals
        .iter()
        .map(|proposal| proposal.input.clone())
        .collect();
    assert_eq!(
        typed,
        [
            Input::Type("Lookout test message".into()),
            Input::Type("a".repeat(500))
        ]
    );
}

#[tokio::test]
async fn typing_more_than_one_line_of_five_hundred_characters_fails_the_task() {
    let invalid: [Plan; 4] = [
        |_, view| type_line(String::new(), view),
        |_, view| type_line("Hello\nworld".into(), view),
        |_, view| type_line("Hello\u{2028}world".into(), view),
        |_, view| type_line("a".repeat(501), view),
    ];
    for plan in invalid {
        let mut desk = Desk::new(&[]);
        let task = run_without_stop(&Planner::new(plan), &mut desk, "Send a test email").await;
        assert_eq!(task.ending, Ending::Failed);
        assert_eq!(
            task.result,
            "Typing requires one line of at most 500 characters"
        );
        assert!(task.steps.is_empty());
        assert!(desk.proposals.is_empty());
    }
}

#[tokio::test]
async fn stop_during_the_model_call_keeps_the_steps_taken() {
    let mut session = Session::default();
    let mut model = Planner::new(click);
    model.hang_at = Some(2);
    let stop = signal(&model.stop);
    let (task, events) = run(&mut session, &model, &mut Desk::new(&[]), "Send it", stop).await;
    assert_eq!(task.ending, Ending::Stopped);
    assert_eq!(task.result, "Stopped before the task finished.");
    assert_eq!(task.steps, executed(2));
    assert_eq!(
        events,
        [
            Started, TEXT, Capturing, IMAGE, Capturing, IMAGE, Capturing, IMAGE, Cancelled
        ]
    );
    assert_eq!(
        session.history(),
        [exchange(
            "Send it",
            format!(
                "Stopped before the task finished.\n{}",
                describe(&executed(2))
            )
        )]
    );
}

#[tokio::test]
async fn stop_during_act_keeps_the_steps_taken() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    desk.hang_act = Some(2);
    let stop = signal(&desk.stop);
    let (task, events) = run(&mut Session::default(), &model, &mut desk, "Send it", stop).await;
    assert_eq!(task.ending, Ending::Stopped);
    assert_eq!(task.steps, executed(1));
    assert_eq!(desk.proposals.len(), 2);
    assert_eq!(
        events.iter().filter(|event| **event == Cancelled).count(),
        1
    );
    assert_eq!(events.last(), Some(&Cancelled));
}

#[tokio::test]
async fn a_step_that_finishes_as_stop_arrives_is_recorded() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    desk.stop_in_act = Some(1);
    let stop = signal(&desk.stop);
    let (task, _) = run(&mut Session::default(), &model, &mut desk, "Send it", stop).await;
    assert_eq!(task.ending, Ending::Stopped);
    assert_eq!(task.steps, executed(1));
    assert_eq!(desk.refreshes, 0);
}

#[tokio::test]
async fn stop_during_refresh_keeps_the_steps_taken() {
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    desk.hang_refresh = Some(1);
    let stop = signal(&desk.stop);
    let (task, events) = run(&mut Session::default(), &model, &mut desk, "Send it", stop).await;
    assert_eq!(task.ending, Ending::Stopped);
    assert_eq!(task.steps, executed(1));
    assert_eq!(desk.refreshes, 1);
    assert_eq!(events.last(), Some(&Cancelled));
}

#[tokio::test]
async fn a_model_error_fails_with_its_text() {
    let model = Planner::new(|steps, view| match steps.len() {
        0 => click(steps, view),
        _ => Err(anyhow!("connection refused").context("Model offline")),
    });
    let (task, events) = run(
        &mut Session::default(),
        &model,
        &mut Desk::new(&[]),
        "Send it",
        pending(),
    )
    .await;
    assert_eq!(task.ending, Ending::Failed);
    assert_eq!(task.result, "Model offline: connection refused");
    assert_eq!(task.reply, None);
    assert_eq!(task.steps, executed(1));
    assert_eq!(events.last(), Some(&Failed));
}

async fn session_with_one_exchange() -> Result<Session> {
    let mut session = Session::default();
    session
        .ask(
            &Planner::new(|_, _| Ok(Decision::Answer("ok".into()))),
            None::<&Shot>,
            "first",
            |_| {},
        )
        .await?;
    Ok(session)
}

#[tokio::test]
async fn failed_without_steps_leaves_history_unchanged() -> Result<()> {
    let mut session = session_with_one_exchange().await?;
    let failing = Planner::new(|_, _| Err(anyhow!("Model offline")));
    let (task, events) = run(
        &mut session,
        &failing,
        &mut Desk::new(&[]),
        "Send it",
        pending(),
    )
    .await;
    assert_eq!(task.ending, Ending::Failed);
    assert_eq!(events, [Started, TEXT, Failed]);
    assert_eq!(session.history(), [exchange("first", "ok".into())]);
    Ok(())
}

#[tokio::test]
async fn stopped_without_steps_leaves_history_unchanged() -> Result<()> {
    let mut session = session_with_one_exchange().await?;
    let mut waiting = Planner::new(click);
    waiting.hang_at = Some(0);
    let stop = signal(&waiting.stop);
    let (task, events) = run(&mut session, &waiting, &mut Desk::new(&[]), "Send it", stop).await;
    assert_eq!(task.ending, Ending::Stopped);
    assert!(task.steps.is_empty());
    assert_eq!(events, [Started, TEXT, Cancelled]);
    assert_eq!(session.history(), [exchange("first", "ok".into())]);
    Ok(())
}

#[tokio::test]
async fn an_empty_answer_without_screen_leaves_history_unchanged() -> Result<()> {
    let mut session = session_with_one_exchange().await?;
    let mut screen = Desk::new(&[]);
    screen.shot = None;
    let (task, _) = run(
        &mut session,
        &Planner::new(|_, _| Ok(Decision::Answer("   ".into()))),
        &mut screen,
        "Send it",
        pending(),
    )
    .await;
    assert_eq!(task.ending, Ending::Failed);
    assert_eq!(task.result, "Empty answer");
    assert_eq!(session.history(), [exchange("first", "ok".into())]);
    Ok(())
}

#[tokio::test]
async fn dropping_a_task_emits_cancelled_once_and_keeps_history() {
    let mut session = Session::default();
    let mut model = Planner::new(click);
    model.hang_at = Some(1);
    let mut desk = Desk::new(&[]);
    let mut events = Vec::new();
    {
        let task = session.run_task(&model, &mut desk, "Send it", pending(), |event| {
            events.push(event)
        });
        let mut task = std::pin::pin!(task);
        let mut context = Context::from_waker(Waker::noop());
        for _ in 0..3 {
            assert!(task.as_mut().poll(&mut context).is_pending());
        }
    }
    assert_eq!(
        events,
        [Started, TEXT, Capturing, IMAGE, Capturing, IMAGE, Cancelled]
    );
    assert!(session.history().is_empty());
}

#[test]
fn tasks_can_run_on_another_thread() {
    fn send(_: &impl Send) {}
    let mut session = Session::default();
    let model = Planner::new(click);
    let mut desk = Desk::new(&[]);
    send(&session.run_task(&model, &mut desk, "Send it", pending(), |_| {}));
}

fn recorded(kind: StepKind, text: &str, outcome: StepOutcome) -> Step {
    Step {
        kind,
        text: text.into(),
        outcome,
    }
}

#[test]
fn describe_lists_each_step_with_its_checked_result() {
    let input = |input, text, outcome| recorded(StepKind::Input(input), text, outcome);
    let typed = Input::Type("Amsterdam".into());
    let steps = [
        input(Input::Click, "Search", StepOutcome::Executed),
        input(typed, "Search", StepOutcome::Stale),
        input(Input::Enter, "Search", StepOutcome::Unverified),
        input(Input::Click, "Send \"now\"", StepOutcome::Declined),
        recorded(StepKind::Open, "Chrome", StepOutcome::Executed),
        input(
            Input::Scroll(Direction::Down),
            "Results",
            StepOutcome::Executed,
        ),
        input(Input::ClickMoving, "Video", StepOutcome::Executed),
    ];
    assert_eq!(
        describe(&steps),
        "Steps already taken for this request, oldest first, with the result Lookout recorded:\n\
         1. click \"Search\": executed\n\
         2. type \"Amsterdam\" into \"Search\": not executed because the target changed or was unavailable\n\
         3. press Enter in \"Search\": sent but not verified\n\
         4. click \"Send \\\"now\\\"\": declined by the user\n\
         5. open \"Chrome\": executed\n\
         6. scroll down in \"Results\": executed\n\
         7. click \"Video\": executed"
    );
}

fn open_then_answer(steps: &[Step], _: View<'_>) -> Result<Decision> {
    Ok(match steps.len() {
        0 => Decision::Open("Chrome".into()),
        _ => Decision::Answer("Opened".into()),
    })
}

fn open_each_step(_: &[Step], _: View<'_>) -> Result<Decision> {
    Ok(Decision::Open("Chrome".into()))
}

fn opened(outcome: StepOutcome) -> Step {
    Step {
        kind: StepKind::Open,
        text: "Chrome".into(),
        outcome,
    }
}

#[tokio::test]
async fn an_open_step_needs_no_observation_and_refreshes_the_screen() {
    let model = Planner::new(open_then_answer);
    let mut desk = Desk::new(&[]);
    let mut session = Session::default();
    let (task, events) = run(&mut session, &model, &mut desk, "Open Chrome", pending()).await;
    assert_eq!(task.ending, Ending::Done);
    assert_eq!(task.steps, [opened(StepOutcome::Executed)]);
    assert_eq!(desk.opened, ["Chrome"]);
    assert!(desk.proposals.is_empty());
    assert_eq!(desk.refreshes, 1);
    assert_eq!(desk.captures(), 1);
    assert_eq!(model.seen(), [(0, Seen::Available), (1, Seen::Observed)]);
    assert_eq!(events, [Started, TEXT, Capturing, IMAGE, Completed]);
    assert!(
        session.history()[0]
            .answer
            .ends_with("\n1. open \"Chrome\": executed")
    );
}

#[tokio::test]
async fn an_application_name_is_trimmed_and_may_have_sixty_four_characters() {
    let valid: [Plan; 2] = [
        |_, _| Ok(Decision::Open("  Chrome \t".into())),
        |_, _| Ok(Decision::Open("a".repeat(64))),
    ];
    let mut desk = Desk::new(&[StepOutcome::Declined, StepOutcome::Declined]);
    for plan in valid {
        run_without_stop(&Planner::new(plan), &mut desk, "Open it").await;
    }
    assert_eq!(desk.opened, ["Chrome".to_owned(), "a".repeat(64)]);
}

#[tokio::test]
async fn an_invalid_application_name_fails_the_task_before_opening() {
    let invalid: [Plan; 5] = [
        |_, _| Ok(Decision::Open(String::new())),
        |_, _| Ok(Decision::Open("   ".into())),
        |_, _| Ok(Decision::Open("Chrome\n--incognito".into())),
        |_, _| Ok(Decision::Open("Chrome\u{2028}x".into())),
        |_, _| Ok(Decision::Open("a".repeat(65))),
    ];
    for plan in invalid {
        let mut desk = Desk::new(&[]);
        let task = run_without_stop(&Planner::new(plan), &mut desk, "Open it").await;
        assert_eq!(task.ending, Ending::Failed);
        assert_eq!(
            task.result,
            "Opening requires one application name of at most 64 characters"
        );
        assert!(task.steps.is_empty());
        assert!(desk.opened.is_empty());
    }
}

#[tokio::test]
async fn an_open_step_without_screen_access_pauses_the_task() {
    let mut desk = Desk::new(&[]);
    desk.shot = None;
    let model = Planner::new(open_each_step);
    let task = run_without_stop(&model, &mut desk, "Open Chrome").await;
    assert_eq!(task.ending, Ending::NoScreen);
    assert!(task.steps.is_empty());
    assert!(desk.opened.is_empty());
    assert_eq!(model.seen(), [(0, Seen::Disabled)]);
}

#[tokio::test]
async fn a_declined_open_step_ends_the_task() {
    let mut desk = Desk::new(&[StepOutcome::Declined]);
    let task = run_without_stop(&Planner::new(open_each_step), &mut desk, "Open Chrome").await;
    assert_eq!(task.ending, Ending::Declined);
    assert_eq!(task.steps, [opened(StepOutcome::Declined)]);
    assert_eq!(desk.refreshes, 0);
}

#[tokio::test]
async fn open_steps_count_toward_failures_and_the_budget() {
    let mut desk = Desk::new(&[StepOutcome::Stale; MAX_FAILED_STEPS]);
    let task = run_without_stop(&Planner::new(open_each_step), &mut desk, "Open Chrome").await;
    assert_eq!(task.ending, Ending::Failures);
    assert_eq!(desk.opened.len(), MAX_FAILED_STEPS);
    let mut desk = Desk::new(&[]);
    let task = run_without_stop(&Planner::new(open_each_step), &mut desk, "Open Chrome").await;
    assert_eq!(task.ending, Ending::Budget);
    assert_eq!(desk.opened.len(), MAX_STEPS);
}
