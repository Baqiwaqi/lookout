use crate::{
    Capture, Direction, ExactPoint, Exchange, Frame, Input, Model, Point, Reply, TurnEvent,
    turn::{Turn, run_turn},
};
use std::{
    future::{Future, poll_fn},
    iter::once,
    pin::{Pin, pin},
    task::Poll,
};

pub const MAX_STEPS: usize = 25;
pub const MAX_FAILED_STEPS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    Executed,
    Declined,
    Stale,
    Unverified,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StepKind {
    Input(Input),
    Open,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub text: String,
    pub outcome: StepOutcome,
}

#[derive(Debug, PartialEq)]
pub struct Proposal {
    pub frame: Frame,
    pub point: Point,
    pub exact: Option<ExactPoint>,
    pub input: Input,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Done,
    Stuck,
    Declined,
    Stopped,
    Budget,
    Failures,
    NoScreen,
    Failed,
}

#[derive(Debug, PartialEq)]
pub struct Task {
    pub ending: Ending,
    pub result: String,
    pub reply: Option<Reply>,
    pub steps: Vec<Step>,
}

pub trait Screen {
    type Source: Capture + Sync;
    fn source(&self) -> Option<&Self::Source>;
    fn act(&mut self, proposal: Proposal) -> impl Future<Output = StepOutcome> + Send;
    fn open(&mut self, application: String) -> impl Future<Output = StepOutcome> + Send;
    fn refresh(&mut self) -> impl Future<Output = bool> + Send;
}

enum Planned {
    Act(Proposal),
    Open(String),
}

enum Finish {
    Answered(Reply),
    Ended(Ending),
}

impl Finish {
    fn task(self, steps: Vec<Step>) -> Task {
        match self {
            Finish::Answered(reply) => answered(reply, steps),
            Finish::Ended(ending) => end(ending, steps),
        }
    }
}

pub fn describe(steps: &[Step]) -> String {
    let lines = steps.iter().zip(1..).map(|(step, number)| {
        let action = describe_action(&step.kind, &step.text);
        let result = describe_outcome(step.outcome);
        format!("{number}. {action}: {result}")
    });
    once(
        "Steps already taken for this request, oldest first, with the result Lookout recorded:"
            .to_owned(),
    )
    .chain(lines)
    .collect::<Vec<_>>()
    .join("\n")
}

fn describe_action(kind: &StepKind, text: &str) -> String {
    match kind {
        StepKind::Input(Input::Click | Input::ClickMoving) => format!("click {text:?}"),
        StepKind::Input(Input::Type(value)) => format!("type {value:?} into {text:?}"),
        StepKind::Input(Input::Enter) => format!("press Enter in {text:?}"),
        StepKind::Input(Input::Scroll(Direction::Up)) => format!("scroll up in {text:?}"),
        StepKind::Input(Input::Scroll(Direction::Down)) => format!("scroll down in {text:?}"),
        StepKind::Open => format!("open {text:?}"),
    }
}

fn describe_outcome(outcome: StepOutcome) -> &'static str {
    match outcome {
        StepOutcome::Executed => "executed",
        StepOutcome::Stale => "not executed because the target changed or was unavailable",
        StepOutcome::Unverified => "sent but not verified",
        StepOutcome::Declined => "declined by the user",
    }
}

pub(super) async fn run(
    model: &impl Model,
    screen: &mut impl Screen,
    history: &[Exchange],
    question: &str,
    stop: impl Future<Output = ()>,
    emit: &mut impl FnMut(TurnEvent),
) -> Task {
    let mut stop = pin!(stop);
    let mut steps = Vec::new();
    loop {
        let turn = run_turn(model, screen.source(), history, question, &steps, emit);
        let planned = match race(&mut stop, turn, false).await {
            None => return end(Ending::Stopped, steps),
            Some(Err(error)) => return failed(&error, steps),
            Some(Ok(turn)) => plan(turn, screen.source().is_some()),
        };
        let planned = match planned {
            Ok(planned) => planned,
            Err(finish) => return finish.task(steps),
        };
        let Some(step) = race(&mut stop, take(screen, planned), true).await else {
            return end(Ending::Stopped, steps);
        };
        steps.push(step);
        if let Some(ending) = ending_after_step(&steps) {
            return end(ending, steps);
        }
        match race(&mut stop, screen.refresh(), false).await {
            None => return end(Ending::Stopped, steps),
            Some(false) => return end(Ending::NoScreen, steps),
            Some(true) => {}
        }
    }
}

fn plan(turn: Turn, screen_available: bool) -> Result<Planned, Finish> {
    match turn {
        Turn::Open(_) if !screen_available => Err(Finish::Ended(Ending::NoScreen)),
        Turn::Open(application) => Ok(Planned::Open(application)),
        Turn::Reply(reply) => into_proposal(reply)
            .map(Planned::Act)
            .map_err(Finish::Answered),
    }
}

async fn take(screen: &mut impl Screen, planned: Planned) -> Step {
    match planned {
        Planned::Act(proposal) => {
            let (kind, text) = (
                StepKind::Input(proposal.input.clone()),
                proposal.text.clone(),
            );
            let outcome = screen.act(proposal).await;
            Step {
                kind,
                text,
                outcome,
            }
        }
        Planned::Open(application) => {
            let text = application.clone();
            let outcome = screen.open(application).await;
            Step {
                kind: StepKind::Open,
                text,
                outcome,
            }
        }
    }
}

async fn race<T>(
    stop: &mut Pin<&mut impl Future<Output = ()>>,
    work: impl Future<Output = T>,
    keep_finished: bool,
) -> Option<T> {
    let mut work = pin!(work);
    let mut started = false;
    poll_fn(|cx| {
        if started && let Poll::Ready(value) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(value));
        }
        if stop.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        if started {
            return Poll::Pending;
        }
        started = keep_finished;
        work.as_mut().poll(cx).map(Some)
    })
    .await
}

fn end(ending: Ending, steps: Vec<Step>) -> Task {
    let result = match ending {
        Ending::Declined => "The user did not confirm the last step.".to_owned(),
        Ending::Budget => format!("Stopped after {MAX_STEPS} steps."),
        Ending::Failures => {
            format!("Stopped after {MAX_FAILED_STEPS} steps in a row could not be completed.")
        }
        Ending::NoScreen => {
            "Paused because Lookout could not see the screen after the last step.".to_owned()
        }
        _ => "Stopped before the task finished.".to_owned(),
    };
    Task {
        ending,
        result,
        reply: None,
        steps,
    }
}

fn failed(error: &anyhow::Error, steps: Vec<Step>) -> Task {
    Task {
        ending: Ending::Failed,
        result: format!("{error:#}"),
        reply: None,
        steps,
    }
}

fn into_proposal(reply: Reply) -> Result<Proposal, Reply> {
    match reply {
        Reply::Highlight {
            frame,
            point,
            exact,
            input: Some(input),
            text,
        } => Ok(Proposal {
            frame,
            point,
            exact,
            input,
            text,
        }),
        reply => Err(reply),
    }
}

fn answered(reply: Reply, steps: Vec<Step>) -> Task {
    Task {
        ending: if matches!(reply, Reply::Stuck(_)) {
            Ending::Stuck
        } else {
            Ending::Done
        },
        result: reply.text().to_owned(),
        reply: Some(reply),
        steps,
    }
}

fn ending_after_step(steps: &[Step]) -> Option<Ending> {
    let failed = steps
        .iter()
        .rev()
        .take(MAX_FAILED_STEPS)
        .filter(|step| matches!(step.outcome, StepOutcome::Stale | StepOutcome::Unverified))
        .count();
    if steps.last()?.outcome == StepOutcome::Declined {
        return Some(Ending::Declined);
    }
    if failed == MAX_FAILED_STEPS {
        return Some(Ending::Failures);
    }
    if steps.len() == MAX_STEPS {
        return Some(Ending::Budget);
    }
    None
}
