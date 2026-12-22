use crate::{
    Capture, Decision, ExactPoint, Exchange, Frame, Input, Model, Point, Refinement, Reply, Step,
    View, Zoom, plain_line,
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

struct Highlighted {
    frame: Frame,
    point: Point,
    text: String,
    input: Option<Input>,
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
    let mut frame = if steps.is_empty() {
        None
    } else {
        Some(capture(source, emit).await?)
    };
    loop {
        let view = current_view(frame.as_ref(), source);
        emit(TurnEvent::AskingModel {
            with_image: frame.is_some(),
        });
        match model.decide(history, question, steps, view).await? {
            Decision::Observe => {
                ensure!(frame.is_none(), "Repeated observation refused");
                frame = Some(capture(source, emit).await?);
            }
            Decision::Open(application) => {
                return Ok(Turn::Open(require_application(&application)?));
            }
            Decision::Answer(text) => return Ok(Turn::Reply(Reply::Answer(require_answer(text)?))),
            Decision::Stuck(text) => return Ok(Turn::Reply(Reply::Stuck(require_answer(text)?))),
            Decision::Point(point, text) => {
                let target = validated(frame, point, text, None)?;
                return Ok(Turn::Reply(
                    refine(model, source, question, target, emit).await?,
                ));
            }
            Decision::Propose(point, text, input) => {
                require_typing(&input)?;
                let target = validated(frame, point, text, Some(input))?;
                return Ok(Turn::Reply(
                    refine(model, source, question, target, emit).await?,
                ));
            }
        }
    }
}

async fn refine(
    model: &impl Model,
    source: Option<&impl Capture>,
    question: &str,
    target: Highlighted,
    emit: &mut impl FnMut(TurnEvent),
) -> Result<Reply> {
    let precise = !matches!(target.input, Some(Input::Scroll(_)));
    let zoom = match (precise && model.refines(), source) {
        (true, Some(source)) => source.zoom(&target.frame, &target.point).await,
        _ => None,
    };
    let Some(zoom) = zoom else {
        return Ok(keep(target, None));
    };
    ensure_zoom(&zoom)?;
    emit(TurnEvent::AskingModel { with_image: true });
    let result = model
        .refine(question, &target.text, target.input.as_ref(), &zoom)
        .await?;
    apply_refinement(target, &zoom, result)
}

fn apply_refinement(target: Highlighted, zoom: &Zoom, result: Refinement) -> Result<Reply> {
    match result {
        Refinement::Keep => Ok(keep(target, None)),
        Refinement::Missing(reason) => {
            let reason = require_answer(reason)?;
            Ok(if target.input.is_some() {
                Reply::Stuck(reason)
            } else {
                Reply::Answer(reason)
            })
        }
        Refinement::Point(refined) => {
            ensure!(
                refined.x < zoom.frame.width && refined.y < zoom.frame.height,
                "Refined point outside zoom"
            );
            let exact = ExactPoint {
                point: Point {
                    x: zoom.origin.x + refined.x,
                    y: zoom.origin.y + refined.y,
                },
                width: zoom.source_width,
                height: zoom.source_height,
            };
            let point = Point {
                x: map_coord(exact.point.x, exact.width, target.frame.width)?,
                y: map_coord(exact.point.y, exact.height, target.frame.height)?,
            };
            Ok(keep(Highlighted { point, ..target }, Some(exact)))
        }
    }
}

fn keep(target: Highlighted, exact: Option<ExactPoint>) -> Reply {
    Reply::Highlight {
        frame: target.frame,
        point: target.point,
        exact,
        text: target.text,
        input: target.input,
    }
}

fn ensure_zoom(zoom: &Zoom) -> Result<()> {
    ensure!(
        zoom.frame.width > 0
            && zoom.frame.height > 0
            && zoom.guess.x < zoom.frame.width
            && zoom.guess.y < zoom.frame.height
            && zoom
                .origin
                .x
                .checked_add(zoom.frame.width)
                .is_some_and(|right| right <= zoom.source_width)
            && zoom
                .origin
                .y
                .checked_add(zoom.frame.height)
                .is_some_and(|bottom| bottom <= zoom.source_height),
        "Invalid zoom region"
    );
    Ok(())
}

fn map_coord(point: u32, from: u32, to: u32) -> Result<u32> {
    ensure!(from > 0 && to > 0 && point < from, "Point outside image");
    let center = 2 * u128::from(point) + 1;
    let scaled = center * u128::from(to) / (2 * u128::from(from));
    Ok(u32::try_from(scaled)?.min(to - 1))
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

fn validated(
    frame: Option<Frame>,
    point: Point,
    text: String,
    input: Option<Input>,
) -> Result<Highlighted> {
    let frame = frame.ok_or_else(|| anyhow!("No frame to point at"))?;
    ensure!(
        point.x < frame.width && point.y < frame.height,
        "Point outside image"
    );
    ensure!(!text.trim().is_empty(), "Empty label");
    Ok(Highlighted {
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
