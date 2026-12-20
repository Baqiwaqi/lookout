use super::*;
use lookout::{Input, Point, StepOutcome};
use std::{fs, sync::Arc};
use tokio::process::Command;

const SCREEN: &str = r#"{"method":"item/tool/call","id":"request","params":{"threadId":"t","turnId":"u","tool":"observe_screen","arguments":{}}}"#;
const FINAL: &str = r#"{"method":"item/started","params":{"threadId":"t","turnId":"u","item":{"type":"agentMessage","phase":"final_answer","id":"a"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"old","itemId":"a","delta":"stale"}}
{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"u","itemId":"a","delta":"Done"}}
{"method":"item/completed","params":{"threadId":"t","turnId":"u","item":{"type":"agentMessage","phase":"final_answer","id":"a","text":"Done"}}}
{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"u","status":"completed"}}}"#;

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

async fn fixture(
    screen: bool,
    events: &str,
    after_image: &str,
    log: &std::path::Path,
) -> ActiveTurn {
    Thread::open(fake_server("disabled", events, after_image, log), screen)
        .await
        .unwrap()
        .start(
            &[],
            "Which file?",
            &[],
            if screen {
                View::Available
            } else {
                View::Disabled
            },
        )
        .await
        .unwrap()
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

#[tokio::test]
async fn returns_the_frame_only_to_the_requesting_turn_without_streaming_json() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = fixture(
        true,
        SCREEN,
        &final_answer(json!({"text":"Done","point":null})),
        log.path(),
    )
    .await;
    let stream = Arc::new(Mutex::new(String::new()));
    let output = stream.clone();
    let codex = CodexTurn::new(move |chunk| output.lock().unwrap().push_str(chunk));
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = Frame {
        width: 1,
        height: 1,
        png: vec![1, 2, 3],
    };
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
        let turn = fixture(available, &event, FINAL, log.path()).await;
        let codex = CodexTurn::new(|_| panic!());
        let view = if available {
            View::Available
        } else {
            View::Disabled
        };
        assert!(codex.listen(turn, view).await.is_err());
        let sent = requests(log.path());
        assert_eq!(sent.len(), 6);
        if !available {
            assert!(sent[3]["params"].get("dynamicTools").is_none());
        }
    }
}

#[tokio::test]
async fn failed_turn_cannot_commit_a_partial_answer() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = fixture(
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
async fn refuses_a_second_screen_request_in_the_same_turn() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = fixture(true, SCREEN, SCREEN, log.path()).await;
    let codex = CodexTurn::new(|_| panic!());
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = Frame {
        width: 1,
        height: 1,
        png: vec![1, 2, 3],
    };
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

fn final_answer(value: Value) -> String {
    FINAL.replace(
        r#""text":"Done""#,
        &format!(r#""text":{}"#, json!(value.to_string())),
    )
}

#[tokio::test]
async fn text_only_turns_stream_plain_answers() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let turn = fixture(false, FINAL, "", log.path()).await;
    let stream = Arc::new(Mutex::new(String::new()));
    let output = stream.clone();
    let codex = CodexTurn::new(move |chunk| output.lock().unwrap().push_str(chunk));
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
async fn direct_screen_turn_uses_one_request_for_image_point_and_answer() {
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1, 2, 3],
    };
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

#[test]
fn rejects_unobserved_invalid_or_duplicate_markers() {
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1],
    };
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

#[tokio::test]
async fn screen_turn_must_complete_before_showing_the_ring() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1],
    };
    let events = final_answer(json!({"point":{"x":8,"y":2},"text":"Here"}))
        .replace(r#""status":"completed""#, r#""status":"failed""#);
    let turn = fixture(true, &events, "", log.path()).await;
    assert!(
        CodexTurn::new(|_| panic!())
            .listen(turn, View::Observed(&frame))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn requested_screenshot_can_propose_typing_but_cannot_execute_it() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let answer = final_answer(json!({
        "point":{"x":8,"y":2}, "text":"Search", "action":"type", "type_text":"Amsterdam"
    }));
    let turn = fixture(true, SCREEN, &answer, log.path()).await;
    let codex = CodexTurn::new(|_| panic!("No proposal should stream"));
    assert!(matches!(
        codex.listen(turn, View::Available).await.unwrap(),
        Decision::Observe
    ));
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1],
    };
    let reply = codex
        .decide(&[], "Type Amsterdam", &[], View::Observed(&frame))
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
        json!(["click", "type", "enter", null])
    );
    assert_eq!(image_count(&sent), 1);
    assert_eq!(sent.len(), 8);
}

#[test]
fn accepts_only_supported_input_on_a_visible_point() {
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1],
    };
    let view = View::Observed(&frame);
    let click = json!({"point":{"x":8,"y":2},"text":"Search","action":"click","type_text":null});
    assert!(matches!(
        screen_reply::parse(&click.to_string(), view).unwrap(),
        Decision::Propose(Point { x: 8, y: 2 }, _, Input::Click)
    ));
    assert!(screen_reply::parse(&click.to_string(), View::Available).is_err());
    let enter = json!({"point":{"x":8,"y":2},"text":"Search","action":"enter","type_text":null,"stuck":false});
    assert!(matches!(
        screen_reply::parse(&enter.to_string(), view).unwrap(),
        Decision::Propose(Point { x: 8, y: 2 }, _, Input::Enter)
    ));
    assert!(screen_reply::parse(&enter.to_string(), View::Available).is_err());
    let stuck = json!({"point":null,"text":"No matching field","action":null,"type_text":null,"stuck":true});
    assert!(matches!(
        screen_reply::parse(&stuck.to_string(), view).unwrap(),
        Decision::Stuck(text) if text == "No matching field"
    ));
    assert!(matches!(
        screen_reply::parse(&stuck.to_string(), View::Available).unwrap(),
        Decision::Stuck(text) if text == "No matching field"
    ));
    assert_eq!(
        screen_reply::schema()["properties"]["action"]["enum"],
        json!(["click", "type", "enter", null])
    );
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
    ] {
        let mut bad = base.clone();
        bad[key] = value;
        assert!(
            screen_reply::parse(&bad.to_string(), view).is_err(),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn continuation_without_pending_state_opens_a_fresh_thread_with_step_log() {
    let frame = Frame {
        width: 9,
        height: 3,
        png: vec![1, 2, 3],
    };
    let history = [Exchange {
        question: "Earlier".to_owned(),
        answer: "Reply".to_owned(),
    }];
    let steps = [
        Step {
            input: Input::Click,
            text: "Search".to_owned(),
            outcome: StepOutcome::Executed,
        },
        Step {
            input: Input::Type("Budget".to_owned()),
            text: "Search".to_owned(),
            outcome: StepOutcome::Executed,
        },
    ];
    let log = tempfile::NamedTempFile::new().unwrap();
    let events = final_answer(json!({
        "point":{"x":8,"y":2},"text":"Search","action":"enter","type_text":null,"stuck":false
    }));
    let codex = CodexTurn::new(|_| panic!("No proposal should stream"));
    let question = "Click Search, type Budget, then press Enter";
    let reply = codex
        .advance_with(&history, question, &steps, View::Observed(&frame), || {
            Ok(fake_server("disabled", &events, "", log.path()))
        })
        .await
        .unwrap();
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
    let params = &sent[5]["params"];
    assert_eq!(
        params["outputSchema"]["properties"]["action"]["enum"],
        json!(["click", "type", "enter", null])
    );
    let input = params["input"].as_array().unwrap();
    assert_eq!(input.len(), 5);
    assert_eq!(input[0]["text"], screen_reply::earlier(&history).unwrap());
    assert_eq!(input[1]["text"], question);
    assert_eq!(input[2]["text"], lookout::describe(&steps));
    assert_eq!(input[3]["text"], screen_reply::instructions(&frame));
    assert_eq!(input[4]["url"], "data:image/png;base64,AQID");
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
