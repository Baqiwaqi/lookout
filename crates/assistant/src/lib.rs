mod session;
mod turn;

pub use session::Session;
pub use turn::{TurnEvent, ask};

use anyhow::Result;
use std::future::Future;

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, PartialEq)]
pub struct Point {
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, PartialEq)]
pub enum Input {
    Click,
    Type(String),
}

pub fn plain_line(text: &str) -> bool {
    !text.is_empty()
        && !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

pub enum Decision {
    Answer(String),
    Observe,
    Point(Point, String),
    Propose(Point, String, Input),
}

pub enum Reply {
    Answer(String),
    Highlight {
        frame: Frame,
        point: Point,
        input: Option<Input>,
        text: String,
    },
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
        view: View<'_>,
    ) -> impl Future<Output = Result<Decision>> + Send;
}

pub trait Capture {
    fn capture(&self) -> impl Future<Output = Result<Frame>> + Send;
}
