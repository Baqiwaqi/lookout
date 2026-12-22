mod session;
mod task;
mod turn;

pub use session::Session;
pub use task::{
    Ending, MAX_FAILED_STEPS, MAX_STEPS, Proposal, Screen, Step, StepKind, StepOutcome, Task,
    describe,
};
pub use turn::{TurnEvent, ask};

use anyhow::Result;
use std::future::Future;

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactPoint {
    pub point: Point,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, PartialEq)]
pub struct Zoom {
    pub frame: Frame,
    pub guess: Point,
    pub origin: Point,
    pub source_width: u32,
    pub source_height: u32,
}

#[derive(Debug, PartialEq)]
pub enum Refinement {
    Keep,
    Point(Point),
    Missing(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Click,
    ClickMoving,
    Type(String),
    Enter,
    Scroll(Direction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Answer(String),
    Observe,
    Open(String),
    Point(Point, String),
    Propose(Point, String, Input),
    Stuck(String),
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Answer(String),
    Highlight {
        frame: Frame,
        point: Point,
        exact: Option<ExactPoint>,
        input: Option<Input>,
        text: String,
    },
    Stuck(String),
}

impl Reply {
    pub(crate) fn text(&self) -> &str {
        match self {
            Reply::Answer(text) | Reply::Highlight { text, .. } | Reply::Stuck(text) => text,
        }
    }
}

#[derive(Clone, Copy)]
pub enum View<'a> {
    Disabled,
    Available,
    Observed(&'a Frame),
}

#[derive(Debug, PartialEq)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

pub trait Model {
    fn decide(
        &self,
        history: &[Exchange],
        question: &str,
        steps: &[Step],
        view: View<'_>,
    ) -> impl Future<Output = Result<Decision>> + Send;

    fn refines(&self) -> bool {
        false
    }

    fn refine(
        &self,
        _question: &str,
        _text: &str,
        _input: Option<&Input>,
        _zoom: &Zoom,
    ) -> impl Future<Output = Result<Refinement>> + Send {
        std::future::ready(Ok(Refinement::Keep))
    }
}

pub trait Capture {
    fn capture(&self) -> impl Future<Output = Result<Frame>> + Send;

    fn zoom(&self, _frame: &Frame, _point: &Point) -> impl Future<Output = Option<Zoom>> + Send {
        std::future::ready(None)
    }
}

pub fn plain_line(text: &str) -> bool {
    !text.is_empty()
        && !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}
