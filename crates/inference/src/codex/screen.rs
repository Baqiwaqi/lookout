use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use lookout::{Decision, Frame, Point, View};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn image(frame: &Frame) -> Value {
    let url = format!("data:image/png;base64,{}", STANDARD.encode(&frame.png));
    json!({"type":"image","url":url})
}

pub(super) fn instructions(frame: &Frame) -> String {
    format!(
        "The attached desktop is {} by {} pixels. For a location question, give the center of the requested control in zero-based pixels from the top left and keep text brief (1-4 words). Ignore old Lookout rings and previews. Otherwise, or if the target is missing, set point to null. Never guess.",
        frame.width, frame.height
    )
}

pub(super) fn schema() -> Value {
    json!({
        "type":"object","additionalProperties":false,"required":["point","text"],
        "properties":{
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
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    x: u32,
    y: u32,
}

pub(super) fn parse(text: &str, view: View<'_>) -> Result<Decision> {
    let Answer { point, text } = serde_json::from_str(text)?;
    let Some(Marker { x, y }) = point else {
        return Ok(Decision::Answer(text));
    };
    let View::Observed(frame) = view else {
        anyhow::bail!("Marker without a screenshot")
    };
    ensure!(
        x < frame.width && y < frame.height,
        "Marker outside screenshot"
    );
    Ok(Decision::Point(Point { x, y }, text))
}
