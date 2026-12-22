use super::*;
use crate::task_rules::{STUCK_ONLY_WHEN, TYPING_RULE};
use lookout::{Direction, Input, Point, StepKind, StepOutcome};
use std::{fs, sync::Arc};
use tokio::process::Command;

const SCREEN: &str = r#"{"method":"item/tool/call","id":"request","params":{"threadId":"t","turnId":"u","tool":"observe_screen","arguments":{}}}"#;
const FINAL: &str = r#"{"method":"item/started","params":{"threadId":"t","turnId":"u","item":{"type":"agentMessage","phase":"final_answer","id":"a"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"old","itemId":"a","delta":"stale"}}
{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"u","itemId":"a","delta":"Done"}}
{"method":"item/completed","params":{"threadId":"t","turnId":"u","item":{"type":"agentMessage","phase":"final_answer","id":"a","text":"Done"}}}
{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"u","status":"completed"}}}"#;
const CONTINUED_QUESTION: &str = "Click Search, type Budget, then press Enter";

fn fake_server(status: &str, events: &str, after_image: &str, log: &std::path::Path) -> AppServer {
    let mut command = Command::new("sh");
    command.args(["-ec", r#"
        read_request() { IFS= read -r line && printf '%s\n' "$line" >> "$1"; }
        read_request "$1"
        echo '{"id":1,"result":{}}'
        read_request "$1"
        read_request "$1"
        echo '{"id":2,"result":{"config":{"mcp_servers":{"extra":{"command":"mock"}}}}}'
        read_request "$1"
        echo '{"id":3,"result":{"thread":{"id":"t","ephemeral":true},"modelProvider":"openai","approvalPolicy":"never","sandbox":{"type":"readOnly","networkAccess":false}}}'
        read_request "$1"
        printf '{"id":4,"result":{"data":[{"runtimeStatus":"%s"}],"nextCursor":null}}\n' "$4"
        read_request "$1"
        echo '{"id":5,"result":{"turn":{"id":"u"}}}'
        printf '%s\n' "$2"
        read_request "$1"
        echo '{"id":6,"result":{"turnId":"u"}}'
        read_request "$1"
        printf '%s\n' "$3"
        read_request "$1"
    "#, "fake-codex"]).arg(log).arg(events).arg(after_image).arg(status);
    AppServer::spawn(command).unwrap()
}

async fn started_turn(
    can_observe: bool,
    events: &str,
    after_image: &str,
    log: &std::path::Path,
) -> ActiveTurn {
    Thread::open(
        fake_server("disabled", events, after_image, log),
        can_observe,
    )
    .await
    .unwrap()
    .start(&[], "Which file?", &[], view_for(can_observe))
    .await
    .unwrap()
}

fn view_for(can_observe: bool) -> View<'static> {
    if can_observe {
        View::Available
    } else {
        View::Disabled
    }
}

fn requests(log: &std::path::Path) -> Vec<Value> {
    fs::read_to_string(log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn image_count(sent: &[Value]) -> usize {
    sent.iter()
        .filter_map(|message| message["params"]["input"].as_array())
        .flatten()
        .filter(|item| item["type"] == "image")
        .count()
}

fn final_answer(value: Value) -> String {
    FINAL.replace(
        r#""text":"Done""#,
        &format!(r#""text":{}"#, json!(value.to_string())),
    )
}

fn frame(width: u32, height: u32, png: Vec<u8>) -> Frame {
    Frame { width, height, png }
}

fn recording_codex() -> (CodexTurn, Arc<Mutex<String>>) {
    let stream = Arc::new(Mutex::new(String::new()));
    let output = stream.clone();
    let codex = CodexTurn::new(move |chunk| output.lock().unwrap().push_str(chunk));
    (codex, stream)
}

fn earlier_history() -> [Exchange; 1] {
    [Exchange {
        question: "Earlier".to_owned(),
        answer: "Reply".to_owned(),
    }]
}

fn executed(input: Input, text: &str) -> Step {
    Step {
        kind: StepKind::Input(input),
        text: text.to_owned(),
        outcome: StepOutcome::Executed,
    }
}

fn clicked_and_typed() -> [Step; 2] {
    [
        executed(Input::Click, "Search"),
        executed(Input::Type("Budget".to_owned()), "Search"),
    ]
}

async fn continue_without_pending_state(frame: &Frame, log: &std::path::Path) -> Decision {
    let events = final_answer(json!({
        "point":{"x":8,"y":2},"text":"Search","action":"enter","type_text":null,"stuck":false
    }));
    let codex = CodexTurn::new(|_| panic!("No proposal should stream"));
    codex
        .advance_with(
            &earlier_history(),
            CONTINUED_QUESTION,
            &clicked_and_typed(),
            View::Observed(frame),
            || Ok(fake_server("disabled", &events, "", log)),
        )
        .await
        .unwrap()
}

fn click_reply() -> Value {
    json!({"point":{"x":8,"y":2},"text":"Search","action":"click","type_text":null})
}

fn enter_reply() -> Value {
    json!({"point":{"x":8,"y":2},"text":"Search","action":"enter","type_text":null,"stuck":false})
}

fn open_reply() -> Value {
    json!({"point":null,"text":"Chrome","action":"open","type_text":null,"stuck":false})
}

fn stuck_reply() -> Value {
    json!({"point":null,"text":"No matching field","action":null,"type_text":null,"stuck":true})
}

#[tokio::test]
async fn withholds_the_question_if_a_configured_tool_server_remains_active() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let server = fake_server("connected", FINAL, FINAL, log.path());
    assert!(Thread::open(server, true).await.is_err());
    let sent = requests(log.path());
    assert_eq!(
        sent[3]["params"]["config"]["mcp_servers"]["extra"],
        json!({"enabled": false})
    );
    assert!(sent.iter().all(|m| m["method"] != "turn/start"));
}

#[tokio::test]
async fn text_only_turns_stream_plain_answers() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = started_turn(false, FINAL, "", log.path()).await;
    let (codex, stream) = recording_codex();
    let reply = codex.listen(turn, View::Disabled).await.unwrap();
    assert!(matches!(reply, Decision::Answer(text) if text == "Done"));
    assert_eq!(*stream.lock().unwrap(), "Done");
    assert!(
        requests(log.path())[5]["params"]
            .get("outputSchema")
            .is_none()
    );
}

#[tokio::test]
async fn failed_turn_cannot_commit_a_partial_answer() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = started_turn(
        false,
        &FINAL.replace("\"completed\"", "\"failed\""),
        FINAL,
        log.path(),
    )
    .await;
    let codex = CodexTurn::new(|_| {});
    assert!(codex.listen(turn, View::Disabled).await.is_err());
}

#[tokio::test]
async fn returns_the_frame_only_to_the_requesting_turn_without_streaming_json() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let answer = final_answer(json!({"text":"Done","point":null}));
    let turn = started_turn(true, SCREEN, &answer, log.path()).await;
    let (codex, stream) = recording_codex();
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = frame(1, 1, vec![1, 2, 3]);
    let answer = codex
        .decide(&[], "Which file?", &[], View::Observed(&frame))
        .await
        .unwrap();
    assert!(matches!(answer, Decision::Answer(text) if text == "Done"));
    assert!(stream.lock().unwrap().is_empty());
    let sent = requests(log.path());
    assert_eq!(image_count(&sent), 1);
    assert_eq!(
        sent[3]["params"]["dynamicTools"][0]["name"],
        "observe_screen"
    );
    assert_eq!(sent[3]["params"]["environments"], json!([]));
    assert_eq!(sent[3]["params"]["ephemeral"], true);
    assert_eq!(sent[6]["method"], "turn/steer");
    assert_eq!(sent[6]["params"]["expectedTurnId"], "u");
    assert_eq!(
        sent[6]["params"]["input"][0]["url"],
        "data:image/png;base64,AQID"
    );
    assert_eq!(sent[7]["id"], "request");
}

#[tokio::test]
async fn rejects_unapproved_or_unrelated_requests() {
    for (available, event) in [
        (false, SCREEN.to_owned()),
        (true, SCREEN.replace("observe_screen", "click")),
        (true, SCREEN.replace("\"u\"", "\"wrong\"")),
        (true, SCREEN.replace("{}", r#"{"path":"file"}"#)),
    ] {
        let log = tempfile::NamedTempFile::new().unwrap();
        let turn = started_turn(available, &event, FINAL, log.path()).await;
        let codex = CodexTurn::new(|_| panic!());
        assert!(codex.listen(turn, view_for(available)).await.is_err());
        let sent = requests(log.path());
        assert_eq!(sent.len(), 6);
        if !available {
            assert!(sent[3]["params"].get("dynamicTools").is_none());
        }
    }
}

#[tokio::test]
async fn refuses_a_second_screen_request_in_the_same_turn() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = started_turn(true, SCREEN, SCREEN, log.path()).await;
    let codex = CodexTurn::new(|_| panic!());
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = frame(1, 1, vec![1, 2, 3]);
    let result = codex
        .decide(&[], "Which file?", &[], View::Observed(&frame))
        .await;
    assert!(result.is_err());
    let sent = requests(log.path());
    assert_eq!(
        sent.iter().filter(|m| m["method"] == "turn/steer").count(),
        1
    );
}

#[tokio::test]
async fn direct_screen_turn_uses_one_request_for_image_point_and_answer() {
    let frame = frame(9, 3, vec![1, 2, 3]);
    let log = tempfile::NamedTempFile::new().unwrap();
    let events = final_answer(json!({"point":{"x":8,"y":2},"text":"Done"}));
    let thread = Thread::open(fake_server("disabled", &events, "", log.path()), false)
        .await
        .unwrap();
    let codex = CodexTurn {
        pending: Mutex::new(Some(Pending::Direct(Some(thread)))),
        ..CodexTurn::new(|_| panic!("Unexpected JSON delta"))
    };
    assert!(matches!(
        codex
            .decide(&[], "Where?", &[], View::Available)
            .await
            .unwrap(),
        Decision::Observe
    ));
    let preparation = requests(log.path());
    assert_eq!(preparation.len(), 5);
    assert_eq!(preparation[3]["method"], "thread/start");
    assert_eq!(preparation[4]["method"], "mcpServerStatus/list");
    assert!(preparation[3]["params"].get("input").is_none());
    let reply = codex
        .decide(&[], "Where?", &[], View::Observed(&frame))
        .await
        .unwrap();
    assert!(matches!(reply, Decision::Point(Point { x: 8, y: 2 }, text) if text == "Done"));
    let sent = requests(log.path());
    assert_eq!(sent.len(), 6);
    assert_eq!(image_count(&sent), 1);
    assert!(sent[3]["params"].get("dynamicTools").is_none());
    assert_eq!(sent[5]["method"], "turn/start");
    let params = &sent[5]["params"];
    assert_eq!(params["outputSchema"], screen_reply::schema());
    assert_eq!(params["input"][2]["url"], "data:image/png;base64,AQID");
}

#[tokio::test]
async fn screen_turn_must_complete_before_showing_the_ring() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let frame = frame(9, 3, vec![1]);
    let events = final_answer(json!({"point":{"x":8,"y":2},"text":"Here"}))
        .replace(r#""status":"completed""#, r#""status":"failed""#);
    let turn = started_turn(true, &events, "", log.path()).await;
    assert!(
        CodexTurn::new(|_| panic!())
            .listen(turn, View::Observed(&frame))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn requested_screenshot_can_propose_typing_its_own_wording_but_cannot_execute_it() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let answer = final_answer(json!({
        "point":{"x":8,"y":2}, "text":"Search", "action":"type", "type_text":"Amsterdam"
    }));
    let turn = started_turn(true, SCREEN, &answer, log.path()).await;
    let codex = CodexTurn::new(|_| panic!("No proposal should stream"));
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = frame(9, 3, vec![1]);
    let reply = codex
        .decide(&[], "Search for a city", &[], View::Observed(&frame))
        .await
        .unwrap();
    assert!(
        matches!(reply, Decision::Propose(Point { x: 8, y: 2 }, _, lookout::Input::Type(value)) if value == "Amsterdam")
    );
    let sent = requests(log.path());
    assert_eq!(
        sent[3]["params"]["dynamicTools"].as_array().unwrap().len(),
        1
    );
    assert_eq!(sent[3]["params"]["sandbox"], "read-only");
    assert_eq!(
        sent[5]["params"]["outputSchema"]["properties"]["action"]["enum"],
        json!([
            "click",
            "click_moving",
            "type",
            "enter",
            "scroll_up",
            "scroll_down",
            "open",
            null
        ])
    );
    assert_eq!(image_count(&sent), 1);
    assert_eq!(sent.len(), 8);
}

#[tokio::test]
async fn continuation_without_pending_state_opens_a_fresh_thread() {
    let frame = frame(9, 3, vec![1, 2, 3]);
    let log = tempfile::NamedTempFile::new().unwrap();
    let reply = continue_without_pending_state(&frame, log.path()).await;
    assert!(matches!(
        reply,
        Decision::Propose(Point { x: 8, y: 2 }, text, Input::Enter) if text == "Search"
    ));
    let sent = requests(log.path());
    assert_eq!(sent.len(), 6);
    assert_eq!(sent[3]["method"], "thread/start");
    assert_eq!(sent[3]["params"]["ephemeral"], true);
    assert!(sent[3]["params"].get("dynamicTools").is_none());
    assert_eq!(sent[5]["method"], "turn/start");
    assert_eq!(image_count(&sent), 1);
    assert_eq!(
        sent[5]["params"]["outputSchema"]["properties"]["action"]["enum"],
        json!([
            "click",
            "click_moving",
            "type",
            "enter",
            "scroll_up",
            "scroll_down",
            "open",
            null
        ])
    );
}

#[tokio::test]
async fn continuation_sends_history_question_step_log_and_screen() {
    let frame = frame(9, 3, vec![1, 2, 3]);
    let log = tempfile::NamedTempFile::new().unwrap();
    continue_without_pending_state(&frame, log.path()).await;
    let sent = requests(log.path());
    let input = sent[5]["params"]["input"].as_array().unwrap();
    assert_eq!(input.len(), 5);
    assert_eq!(
        input[0]["text"],
        screen_reply::earlier(&earlier_history()).unwrap()
    );
    assert_eq!(input[1]["text"], CONTINUED_QUESTION);
    assert_eq!(input[2]["text"], lookout::describe(&clicked_and_typed()));
    assert_eq!(input[3]["text"], screen_reply::instructions(&frame));
    assert_eq!(input[4]["url"], "data:image/png;base64,AQID");
}

#[test]
fn rejects_unobserved_invalid_or_duplicate_markers() {
    let frame = frame(9, 3, vec![1]);
    let valid = r#"{"point":{"x":8,"y":2},"text":"Here"}"#;
    assert!(screen_reply::parse(valid, View::Available).is_err());
    for bad in [
        valid.replace("8", "9"),
        valid.replace("2", "-1"),
        valid.replace("2", r#"2,"click":true"#),
        valid.replace(r#""point":"#, r#""point":null,"point":"#),
        valid.replace("2", "3"),
    ] {
        assert!(screen_reply::parse(&bad, View::Observed(&frame)).is_err());
    }
}

#[test]
fn proposes_click_and_enter_only_on_an_observed_screen() {
    let frame = frame(9, 3, vec![1]);
    let view = View::Observed(&frame);
    let click = click_reply().to_string();
    assert!(matches!(
        screen_reply::parse(&click, view).unwrap(),
        Decision::Propose(Point { x: 8, y: 2 }, _, Input::Click)
    ));
    assert!(screen_reply::parse(&click, View::Available).is_err());
    let enter = enter_reply().to_string();
    assert!(matches!(
        screen_reply::parse(&enter, view).unwrap(),
        Decision::Propose(Point { x: 8, y: 2 }, _, Input::Enter)
    ));
    assert!(screen_reply::parse(&enter, View::Available).is_err());
}

#[test]
fn accepts_a_stuck_reply_with_or_without_a_screen() {
    let frame = frame(9, 3, vec![1]);
    let stuck = stuck_reply().to_string();
    assert!(matches!(
        screen_reply::parse(&stuck, View::Observed(&frame)).unwrap(),
        Decision::Stuck(text) if text == "No matching field"
    ));
    assert!(matches!(
        screen_reply::parse(&stuck, View::Available).unwrap(),
        Decision::Stuck(text) if text == "No matching field"
    ));
}

#[test]
fn screen_instructions_let_the_model_write_open_wording() {
    let instructions = screen_reply::instructions(&frame(9, 3, vec![1]));
    assert!(instructions.contains(TYPING_RULE) && instructions.contains(STUCK_ONLY_WHEN));
    assert!(!instructions.contains("verbatim"));
}

#[test]
fn schema_offers_only_click_type_enter_and_open() {
    assert_eq!(
        screen_reply::schema()["properties"]["action"]["enum"],
        json!([
            "click",
            "click_moving",
            "type",
            "enter",
            "scroll_up",
            "scroll_down",
            "open",
            null
        ])
    );
}

#[test]
fn rejects_unsupported_or_inconsistent_input_proposals() {
    let frame = frame(9, 3, vec![1]);
    let view = View::Observed(&frame);
    let (click, enter, stuck) = (click_reply(), enter_reply(), stuck_reply());
    for (base, key, value) in [
        (&click, "point", Value::Null),
        (&click, "point", json!({"x":9,"y":2})),
        (&click, "action", json!("press_enter")),
        (&click, "action", json!("type")),
        (&click, "type_text", json!("not a click")),
        (&click, "approved", json!(true)),
        (&enter, "type_text", json!("extra")),
        (&enter, "point", Value::Null),
        (&stuck, "point", json!({"x":1,"y":1})),
        (&stuck, "action", json!("click")),
        (&stuck, "type_text", json!("extra")),
        (&open_reply(), "point", json!({"x":1,"y":1})),
        (&open_reply(), "type_text", json!("--incognito")),
        (&open_reply(), "stuck", json!(true)),
        (&open_reply(), "application", json!("Chrome")),
    ] {
        let mut bad = base.clone();
        bad[key] = value;
        assert!(
            screen_reply::parse(&bad.to_string(), view).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn earlier_omits_empty_history() {
    assert_eq!(screen_reply::earlier(&[]), None);
    let history = [Exchange {
        question: "One".to_owned(),
        answer: "Two".to_owned(),
    }];
    assert_eq!(
        screen_reply::earlier(&history).as_deref(),
        Some("Earlier exchanges: [{\"answer\":\"Two\",\"question\":\"One\"}]\n")
    );
}

#[test]
fn proposes_opening_an_application_with_or_without_a_screen() {
    let frame = frame(9, 3, vec![1]);
    let open = open_reply().to_string();
    for view in [View::Available, View::Observed(&frame)] {
        assert_eq!(
            screen_reply::parse(&open, view).unwrap(),
            Decision::Open("Chrome".to_owned())
        );
    }
}

#[tokio::test]
async fn an_available_screen_turn_can_open_an_application_without_observing() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = started_turn(true, &final_answer(open_reply()), "", log.path()).await;
    let codex = CodexTurn::new(|_| panic!("No proposal should stream"));
    assert_eq!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Open("Chrome".to_owned())
    );
    let sent = requests(log.path());
    assert_eq!(image_count(&sent), 0);
    assert!(
        sent[3]["params"]["baseInstructions"]
            .as_str()
            .unwrap()
            .ends_with(screen_reply::OPEN_RULE)
    );
}

fn fake_refine_server(initial: &str, refined: &str, log: &std::path::Path) -> AppServer {
    let mut command = Command::new("sh");
    command
        .args([
            "-ec",
            r#"
        read_request() { IFS= read -r line && printf '%s\n' "$line" >> "$1"; }
        read_request "$1"
        echo '{"id":1,"result":{}}'
        read_request "$1"
        read_request "$1"
        echo '{"id":2,"result":{"config":{}}}'
        read_request "$1"
        echo '{"id":3,"result":{"thread":{"id":"t","ephemeral":true},"modelProvider":"openai","approvalPolicy":"never","sandbox":{"type":"readOnly","networkAccess":false}}}'
        read_request "$1"
        echo '{"id":4,"result":{"data":[],"nextCursor":null}}'
        read_request "$1"
        echo '{"id":5,"result":{"turn":{"id":"u"}}}'
        printf '%s\n' "$2"
        read_request "$1"
        echo '{"id":6,"result":{"turn":{"id":"r"}}}'
        printf '%s\n' "$3"
    "#,
            "fake-codex",
        ])
        .arg(log)
        .arg(initial)
        .arg(refined);
    AppServer::spawn(command).unwrap()
}

fn sample_zoom() -> Zoom {
    Zoom {
        frame: frame(480, 320, vec![4, 5]),
        guess: Point { x: 240, y: 160 },
        origin: Point { x: 100, y: 50 },
        source_width: 1920,
        source_height: 1080,
    }
}

#[tokio::test]
async fn refinement_reuses_the_same_thread_and_parses_crop_coordinates() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let initial = final_answer(click_reply());
    let refined = final_answer(json!({"point":{"x":255,"y":162},"text":"Search"}))
        .replace(r#""u""#, r#""r""#);
    let server = fake_refine_server(&initial, &refined, log.path());
    let overview = frame(9, 3, vec![1]);
    let codex = CodexTurn::new(|_| panic!("No JSON should stream"));
    let decision = codex
        .advance_with(&[], "Click Search", &[], View::Observed(&overview), || {
            Ok(server)
        })
        .await
        .unwrap();
    assert!(matches!(
        decision,
        Decision::Propose(Point { x: 8, y: 2 }, _, Input::Click)
    ));
    let zoom = sample_zoom();
    let result = codex
        .refine_with("Click Search", "Search", Some(&Input::Click), &zoom, || {
            panic!("Expected refinement to reuse the open Codex thread")
        })
        .await
        .unwrap();
    assert_eq!(result, Refinement::Point(Point { x: 255, y: 162 }));
    let sent = requests(log.path());
    assert_eq!(sent.len(), 7);
    assert_eq!(sent[6]["method"], "turn/start");
    assert_eq!(sent[6]["params"]["threadId"], "t");
    assert_eq!(
        sent[6]["params"]["outputSchema"],
        screen_reply::refine_schema()
    );
    assert_eq!(
        sent[6]["params"]["input"][1]["url"],
        "data:image/png;base64,BAU="
    );
}

#[test]
fn parses_refinement_hits_misses_and_bounds() {
    let zoom = Zoom {
        frame: frame(480, 320, vec![1]),
        guess: Point { x: 240, y: 160 },
        origin: Point { x: 0, y: 0 },
        source_width: 1920,
        source_height: 1080,
    };
    assert_eq!(
        screen_reply::parse_refinement(r#"{"point":{"x":12,"y":34},"text":"Send"}"#, &zoom)
            .unwrap(),
        Refinement::Point(Point { x: 12, y: 34 })
    );
    assert_eq!(
        screen_reply::parse_refinement(r#"{"point":null,"text":"Not visible"}"#, &zoom).unwrap(),
        Refinement::Missing("Not visible".into())
    );
    assert!(
        screen_reply::parse_refinement(r#"{"point":{"x":480,"y":34},"text":"Send"}"#, &zoom)
            .is_err()
    );
}

#[test]
fn screen_replies_can_scroll_and_click_a_moving_picture_only_at_a_point() {
    let frame = frame(9, 3, vec![1]);
    for (action, input) in [
        ("click_moving", Input::ClickMoving),
        ("scroll_up", Input::Scroll(Direction::Up)),
        ("scroll_down", Input::Scroll(Direction::Down)),
    ] {
        let mut reply = json!({
            "point":{"x":8,"y":2}, "text":"Video", "action":action, "type_text":null, "stuck":false
        });
        assert_eq!(
            screen_reply::parse(&reply.to_string(), View::Observed(&frame)).unwrap(),
            Decision::Propose(Point { x: 8, y: 2 }, "Video".into(), input)
        );
        reply["point"] = Value::Null;
        assert!(screen_reply::parse(&reply.to_string(), View::Observed(&frame)).is_err());
    }
}
