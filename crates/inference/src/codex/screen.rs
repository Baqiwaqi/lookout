use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use lookout::{Decision, Frame, Input, Point, View};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn image(frame: &Frame) -> Value {
    let url = format!("data:image/png;base64,{}", STANDARD.encode(&frame.png));
    json!({"type":"image","url":url})
}

pub(super) fn instructions(frame: &Frame) -> String {
    format!(
        "The attached desktop is {} by {} pixels. For a location or input request, point to the center of the visible target in zero-based pixels from the top left. Ignore Lookout and its previews. Keep text a short label. Only propose an action for an explicit command in the current request. For one left click set action to click. For typing, including click a field and type, point inside the editable field, set action to type and copy the requested single line verbatim from the current request into type_text. Insertion needs no prior click. Never propose passwords, key presses or submission. Set action and type_text to null for location questions, explanations, missing or ambiguous targets, or unsupported tasks. Set type_text to null unless typing. Set point to null if no clear target. Never guess or claim success.",
        frame.width, frame.height
    )
}

pub(super) fn schema() -> Value {
    json!({
        "type":"object","additionalProperties":false,"required":["point","text","action","type_text"],
        "properties":{
            "action":{"type":["string","null"],"enum":["click","type",null]},
            "type_text":{"type":["string","null"]},
            "point":{"anyOf":[
                {"type":"object","additionalProperties":false,"required":["x","y"],
                 "properties":{"x":{"type":"integer"},"y":{"type":"integer"}}},
                {"type":"null"}
            ]},
            "text":{"type":"string","minLength":1}
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    point: Option<Marker>,
    action: Option<Action>,
    type_text: Option<String>,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Click,
    Type,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    x: u32,
    y: u32,
}

pub(super) fn parse(text: &str, view: View<'_>) -> Result<Decision> {
    let Answer {
        point,
        text,
        action,
        type_text,
    } = serde_json::from_str(text)?;
    let input = match (action, type_text) {
        (None, None) => None,
        (Some(Action::Click), None) => Some(Input::Click),
        (Some(Action::Type), Some(value)) => Some(Input::Type(value)),
        _ => anyhow::bail!("Invalid input proposal"),
    };
    let Some(Marker { x, y }) = point else {
        ensure!(input.is_none(), "Input without a target");
        return Ok(Decision::Answer(text));
    };
    let View::Observed(frame) = view else {
        anyhow::bail!("Marker without a screenshot")
    };
    ensure!(
        x < frame.width && y < frame.height,
        "Marker outside screenshot"
    );
    let point = Point { x, y };
    Ok(match input {
        Some(action) => Decision::Propose(point, text, action),
        None => Decision::Point(point, text),
    })
}
