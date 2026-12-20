use crate::{Capture, Decision, Exchange, Input, Model, Reply, Step, View, plain_line};
use anyhow::{Result, anyhow, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEvent {
    Started,
    AskingModel { with_image: bool },
    Capturing,
    Completed,
    Failed,
    Cancelled,
}

pub async fn ask(
    model: &impl Model,
    source: Option<&impl Capture>,
    question: &str,
) -> Result<Reply> {
    run_turn(model, source, &[], question, &[], &mut |_| {}).await
}

pub(super) async fn run_turn(
    model: &impl Model,
    source: Option<&impl Capture>,
    history: &[Exchange],
    question: &str,
    steps: &[Step],
    emit: &mut impl FnMut(TurnEvent),
) -> Result<Reply> {
    ensure!(!question.trim().is_empty(), "Empty question");
    let mut frame = None;
    if !steps.is_empty() {
        let source = source.ok_or_else(|| anyhow!("Screen access disabled"))?;
        emit(TurnEvent::Capturing);
        frame = Some(source.capture().await?);
    }
    loop {
        let view = match (&frame, source) {
            (Some(image), _) => View::Observed(image),
            (None, Some(_)) => View::Available,
            _ => View::Disabled,
        };
        emit(TurnEvent::AskingModel {
            with_image: frame.is_some(),
        });
        let (point, text, input) = match model.decide(history, question, steps, view).await? {
            Decision::Observe => {
                ensure!(frame.is_none(), "Repeated observation refused");
                let source = source.ok_or_else(|| anyhow!("Screen access disabled"))?;
                emit(TurnEvent::Capturing);
                frame = Some(source.capture().await?);
                continue;
            }
            Decision::Answer(text) => {
                ensure!(!text.trim().is_empty(), "Empty answer");
                return Ok(Reply::Answer(text));
            }
            Decision::Stuck(text) => {
                ensure!(!text.trim().is_empty(), "Empty answer");
                return Ok(Reply::Stuck(text));
            }
            Decision::Point(point, text) => (point, text, None),
            Decision::Propose(point, text, input) => (point, text, Some(input)),
        };
        if let Some(Input::Type(value)) = &input {
            ensure!(
                plain_line(value) && quotes(question, value),
                "Typing requires one line from the current request"
            );
        }
        let frame = frame.ok_or_else(|| anyhow!("No frame to point at"))?;
        ensure!(
            point.x < frame.width && point.y < frame.height,
            "Point outside image"
        );
        ensure!(!text.trim().is_empty(), "Empty label");
        return Ok(Reply::Highlight {
            frame,
            point,
            text,
            input,
        });
    }
}

fn quotes(question: &str, value: &str) -> bool {
    let inside = |edge: Option<char>, neighbour: Option<char>| {
        edge.is_some_and(char::is_alphanumeric) && neighbour.is_some_and(char::is_alphanumeric)
    };
    question.match_indices(value).any(|(start, found)| {
        let before = question[..start].chars().next_back();
        let after = question[start + found.len()..].chars().next();
        !inside(value.chars().next(), before) && !inside(value.chars().next_back(), after)
    })
}

#[cfg(test)]
mod tests {
    use super::quotes;

    #[test]
    fn typed_text_must_be_whole_words_of_the_request() {
        let request = "Type hello@example.com in E-mail, then type Leave at the door.";
        for value in [
            "hello@example.com",
            "Leave at the door",
            "door",
            "E-mail",
            "@",
        ] {
            assert!(quotes(request, value), "{value}");
        }
        for value in [
            "h",
            "ello",
            "example.co",
            "eave at the door",
            "Leave at the doo",
            "evil",
        ] {
            assert!(!quotes(request, value), "{value}");
        }
        assert!(quotes("type a then b", "a"));
        assert!(!quotes("type abc", "a"));
        assert!(quotes("caf\u{e9} au lait", "au"));
        assert!(!quotes("caf\u{e9}s", "caf"));
    }
}
