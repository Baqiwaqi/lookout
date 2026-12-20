use crate::{Capture, Exchange, Frame, Input, Model, Point, Reply, TurnEvent, turn::run_turn};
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
pub struct Step {
    pub input: Input,
    pub text: String,
    pub outcome: StepOutcome,
}

#[derive(Debug, PartialEq)]
pub struct Proposal {
    pub frame: Frame,
    pub point: Point,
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
    fn refresh(&mut self) -> impl Future<Output = bool> + Send;
}

pub fn describe(steps: &[Step]) -> String {
    let lines = steps.iter().zip(1..).map(|(step, number)| {
        let label = &step.text;
        let action = match &step.input {
            Input::Click => format!("click {label:?}"),
            Input::Type(value) => format!("type {value:?} into {label:?}"),
            Input::Enter => format!("press Enter in {label:?}"),
        };
        let result = match step.outcome {
            StepOutcome::Executed => "executed",
            StepOutcome::Stale => "not executed because the target changed or was unavailable",
            StepOutcome::Unverified => "sent but not verified",
            StepOutcome::Declined => "declined by the user",
        };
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
        let reply = match race(&mut stop, turn, false).await {
            None => return end(Ending::Stopped, steps),
            Some(Err(error)) => {
                return Task {
                    ending: Ending::Failed,
                    result: format!("{error:#}"),
                    reply: None,
                    steps,
                };
            }
            Some(Ok(reply)) => reply,
        };
        let (frame, point, input, text) = match reply {
            Reply::Highlight {
                frame,
                point,
                input: Some(input),
                text,
            } => (frame, point, input, text),
            reply => {
                return Task {
                    ending: if matches!(reply, Reply::Stuck(_)) {
                        Ending::Stuck
                    } else {
                        Ending::Done
                    },
                    result: reply.text().to_owned(),
                    reply: Some(reply),
                    steps,
                };
            }
        };
        let proposal = Proposal {
            frame,
            point,
            input: input.clone(),
            text: text.clone(),
        };
        let Some(outcome) = race(&mut stop, screen.act(proposal), true).await else {
            return end(Ending::Stopped, steps);
        };
        steps.push(Step {
            input,
            text,
            outcome,
        });
        let failed = steps
            .iter()
            .rev()
            .take(MAX_FAILED_STEPS)
            .filter(|step| matches!(step.outcome, StepOutcome::Stale | StepOutcome::Unverified))
            .count();
        if outcome == StepOutcome::Declined {
            return end(Ending::Declined, steps);
        }
        if failed == MAX_FAILED_STEPS {
            return end(Ending::Failures, steps);
        }
        if steps.len() == MAX_STEPS {
            return end(Ending::Budget, steps);
        }
        match race(&mut stop, screen.refresh(), false).await {
            None => return end(Ending::Stopped, steps),
            Some(false) => return end(Ending::NoScreen, steps),
            Some(true) => {}
        }
    }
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
