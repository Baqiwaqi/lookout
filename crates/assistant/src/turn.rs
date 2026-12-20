use crate::{
    Capture, Decision, Exchange, Frame, Input, Model, Point, Reply, Step, View, plain_line,
};
use anyhow::{Result, anyhow, bail, ensure};

const MAX_APPLICATION_CHARS: usize = 64;
const MAX_TYPED_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEvent {
    Started,
    AskingModel { with_image: bool },
    Capturing,
    Completed,
    Failed,
    Cancelled,
}

pub(super) enum Turn {
    Reply(Reply),
    Open(String),
}

impl Turn {
    pub(super) fn into_reply(self) -> Result<Reply> {
        match self {
            Turn::Reply(reply) => Ok(reply),
            Turn::Open(_) => bail!("Opening an application requires a task"),
        }
    }
}

pub async fn ask(
    model: &impl Model,
    source: Option<&impl Capture>,
    question: &str,
) -> Result<Reply> {
    run_turn(model, source, &[], question, &[], &mut |_| {})
        .await
        .and_then(Turn::into_reply)
}

pub(super) async fn run_turn(
    model: &impl Model,
    source: Option<&impl Capture>,
    history: &[Exchange],
    question: &str,
    steps: &[Step],
    emit: &mut impl FnMut(TurnEvent),
) -> Result<Turn> {
    ensure!(!question.trim().is_empty(), "Empty question");
    let mut frame = None;
    if !steps.is_empty() {
        frame = Some(capture(source, emit).await?);
    }
    loop {
        let view = current_view(frame.as_ref(), source);
        emit(TurnEvent::AskingModel {
            with_image: frame.is_some(),
        });
        let reply = match model.decide(history, question, steps, view).await? {
            Decision::Observe => {
                ensure!(frame.is_none(), "Repeated observation refused");
                frame = Some(capture(source, emit).await?);
                continue;
            }
            Decision::Open(application) => {
                return Ok(Turn::Open(require_application(&application)?));
            }
            Decision::Answer(text) => Reply::Answer(require_answer(text)?),
            Decision::Stuck(text) => Reply::Stuck(require_answer(text)?),
            Decision::Point(point, text) => highlight(frame, point, text, None)?,
            Decision::Propose(point, text, input) => {
                require_typing(&input)?;
                highlight(frame, point, text, Some(input))?
            }
        };
        return Ok(Turn::Reply(reply));
    }
}

async fn capture(source: Option<&impl Capture>, emit: &mut impl FnMut(TurnEvent)) -> Result<Frame> {
    let source = source.ok_or_else(|| anyhow!("Screen access disabled"))?;
    emit(TurnEvent::Capturing);
    source.capture().await
}

fn current_view<'a>(frame: Option<&'a Frame>, source: Option<&impl Capture>) -> View<'a> {
    match (frame, source) {
        (Some(image), _) => View::Observed(image),
        (None, Some(_)) => View::Available,
        _ => View::Disabled,
    }
}

fn require_answer(text: String) -> Result<String> {
    ensure!(!text.trim().is_empty(), "Empty answer");
    Ok(text)
}

fn highlight(
    frame: Option<Frame>,
    point: Point,
    text: String,
    input: Option<Input>,
) -> Result<Reply> {
    let frame = frame.ok_or_else(|| anyhow!("No frame to point at"))?;
    ensure!(
        point.x < frame.width && point.y < frame.height,
        "Point outside image"
    );
    ensure!(!text.trim().is_empty(), "Empty label");
    Ok(Reply::Highlight {
        frame,
        point,
        text,
        input,
    })
}

fn require_application(application: &str) -> Result<String> {
    let name = application.trim();
    ensure!(
        plain_line(name) && name.chars().count() <= MAX_APPLICATION_CHARS,
        "Opening requires one application name of at most {MAX_APPLICATION_CHARS} characters"
    );
    Ok(name.to_owned())
}

fn require_typing(input: &Input) -> Result<()> {
    if let Input::Type(value) = input {
        ensure!(
            plain_line(value) && value.chars().count() <= MAX_TYPED_CHARS,
            "Typing requires one line of at most {MAX_TYPED_CHARS} characters"
        );
    }
    Ok(())
}
