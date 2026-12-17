//! Read-only assistant contracts shared by hosts and adapters.
mod session;
mod turn;

pub use session::Session;
pub use turn::{TurnEvent, ask};

use anyhow::Result;
use std::future::Future;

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

pub enum Decision {
    Answer(String),
    Observe,
    Point(Point, String),
}

pub enum Reply {
    Answer(String),
    Highlight {
        frame: Frame,
        point: Point,
        text: String,
    },
}

#[derive(Clone, Copy)]
pub enum View<'a> {
    Disabled,
    Available,
    Observed(&'a Frame),
}

/// One completed turn. For a highlight, the answer is the label alone.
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
