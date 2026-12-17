use serde::{Deserialize, Serialize};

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
    Answer { text: String },
    Error { code: AskErrorCode },
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AskErrorCode {
    EmptyQuestion,
    Busy,
    ModelNotConfigured,
    RequestFailed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};
    use std::{fs, path::Path};
    use ts_rs::{Config, TS};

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

    fn typescript_bindings() -> String {
        let config = Config::default();
        [
            AskRequest::decl(&config),
            AskOutcome::decl(&config),
            AskErrorCode::decl(&config),
        ]
        .map(|declaration| format!("export {declaration}\n"))
        .join("\n")
    }

    #[test]
    fn conversation_bindings_match_rust() {
        let bindings = typescript_bindings();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../webview/src/conversation/conversation.generated.ts");
        if std::env::var("LOOKOUT_GENERATE_BINDINGS").as_deref() == Ok("1") {
            fs::write(&path, &bindings).unwrap();
        }
        assert_eq!(
            fs::read_to_string(path).expect("Run npm run generate:ipc in apps/desktop/webview"),
            bindings,
            "Run npm run generate:ipc in apps/desktop/webview"
        );
    }
}
