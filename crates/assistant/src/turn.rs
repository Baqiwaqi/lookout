use crate::{Capture, Decision, Exchange, Model, Reply, View};
use anyhow::{Result, ensure};

/// Progress contains no prompts, replies or image data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEvent {
    Started,
    AskingModel { with_image: bool },
    Capturing,
    Completed,
    Failed,
    Cancelled,
}

/// One standalone question with no prior history.
pub async fn ask(
    model: &impl Model,
    source: Option<&impl Capture>,
    question: &str,
) -> Result<Reply> {
    run_turn(model, source, &[], question, &mut |_| {}).await
}

/// At most two model calls and one observation. Dropping this future cancels the turn.
pub(super) async fn run_turn(
    model: &impl Model,
    source: Option<&impl Capture>,
    history: &[Exchange],
    question: &str,
    emit: &mut impl FnMut(TurnEvent),
) -> Result<Reply> {
    ensure!(!question.trim().is_empty(), "Empty question");
    let mut frame = None;
    loop {
        let view = match (&frame, source) {
            (Some(image), _) => View::Observed(image),
            (None, Some(_)) => View::Available,
            _ => View::Disabled,
        };
        emit(TurnEvent::AskingModel {
            with_image: frame.is_some(),
        });
        match model.decide(history, question, view).await? {
            Decision::Observe => {
                ensure!(frame.is_none(), "Repeated observation refused");
                let source = source.ok_or_else(|| anyhow::anyhow!("Screen access disabled"))?;
                emit(TurnEvent::Capturing);
                frame = Some(source.capture().await?);
            }
            Decision::Answer(text) => {
                ensure!(!text.trim().is_empty(), "Empty answer");
                return Ok(Reply::Answer(text));
            }
            Decision::Point(point, text) => {
                let frame = frame.ok_or_else(|| anyhow::anyhow!("No frame to point at"))?;
                ensure!(
                    point.x < frame.width && point.y < frame.height,
                    "Point outside image"
                );
                ensure!(!text.trim().is_empty(), "Empty label");
                return Ok(Reply::Highlight { frame, point, text });
            }
        }
    }
}
