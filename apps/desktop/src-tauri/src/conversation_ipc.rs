use crate::{
    conversation::{Conversation, Outcome},
    screen_consent,
};
use lookout_inference::Chat;
use lookout_observation::Source;
use serde::{Deserialize, Serialize};
use std::env;
use tauri::{Manager, Window, ipc::Channel};

#[derive(Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct AskRequest {
    pub question: String,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskOutcome {
    Answer { text: String, used_screen: bool },
    Cancelled,
    Error { code: AskErrorCode },
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AskErrorCode {
    EmptyQuestion,
    Busy,
    ModelNotConfigured,
    CaptureFailed,
    RequestFailed,
}

impl From<Outcome> for AskOutcome {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Answer { text, used_screen } => Self::Answer { text, used_screen },
            Outcome::Cancelled => Self::Cancelled,
            Outcome::CaptureFailed => Self::Error {
                code: AskErrorCode::CaptureFailed,
            },
            Outcome::RequestFailed => Self::Error {
                code: AskErrorCode::RequestFailed,
            },
        }
    }
}

#[tauri::command]
pub fn ask(window: Window, request: AskRequest, outcome: Channel<AskOutcome>) {
    start(window, request, outcome, false);
}

#[tauri::command]
pub fn ask_with_screen(window: Window, request: AskRequest, outcome: Channel<AskOutcome>) {
    start(window, request, outcome, true);
}

#[tauri::command]
pub fn stop(state: tauri::State<'_, Conversation>, id: u32) {
    state.cancel(Some(id));
}

fn start(window: Window, request: AskRequest, outcome: Channel<AskOutcome>, screen: bool) {
    let fail = |code| {
        let _ = outcome.send(AskOutcome::Error { code });
    };
    if request.question.trim().is_empty() {
        return fail(AskErrorCode::EmptyQuestion);
    }
    let Some(name) = env::var("LOOKOUT_MODEL")
        .ok()
        .filter(|name| !name.trim().is_empty())
    else {
        return fail(AskErrorCode::ModelNotConfigured);
    };
    let server =
        env::var("LOOKOUT_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:11434/v1".into());
    let Ok(model) = Chat::new(&server, name, env::var("LOOKOUT_API_KEY").ok()) else {
        return fail(AskErrorCode::RequestFailed);
    };
    let Some(turn) = window.state::<Conversation>().start(outcome.id()) else {
        return fail(AskErrorCode::Busy);
    };
    let source = match capture_source(screen, || {
        window.is_focused().unwrap_or(false)
            && window
                .gtk_window()
                .is_ok_and(|parent| screen_consent::confirm(&parent, &server))
    }) {
        Ok(source) => source,
        Err(cancelled) => {
            drop(turn);
            let _ = outcome.send(cancelled);
            return;
        }
    };
    tauri::async_runtime::spawn(async move {
        let reply = turn.ask(&model, source.as_ref(), &request.question).await;
        let _ = outcome.send(reply.into());
    });
}

fn capture_source(
    screen: bool,
    confirm: impl FnOnce() -> bool,
) -> Result<Option<Source>, AskOutcome> {
    if !screen {
        return Ok(None);
    }
    if !confirm() {
        return Err(AskOutcome::Cancelled);
    }
    Ok(Some(Source::Desktop))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn only_a_confirmed_screen_request_gets_a_capture_source() {
        assert!(matches!(
            capture_source(false, || panic!("Unexpected prompt")),
            Ok(None)
        ));
        assert!(matches!(
            capture_source(true, || false),
            Err(AskOutcome::Cancelled)
        ));
        assert!(matches!(
            capture_source(true, || true),
            Ok(Some(Source::Desktop))
        ));
    }

    #[test]
    fn webview_can_send_only_the_question() {
        let request = from_value::<AskRequest>(json!({"question": "Where does it go?"})).unwrap();
        assert_eq!(request.question, "Where does it go?");

        for input in [
            json!({"question": "Where?", "history": []}),
            json!({"question": "Where?", "screen": true}),
            json!({"question": "Where?", "apiKey": "fixture"}),
        ] {
            assert!(AskRequest::deserialize(&input).is_err(), "{input}");
        }
    }
}
