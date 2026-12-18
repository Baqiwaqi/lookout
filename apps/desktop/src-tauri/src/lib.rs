pub mod click_confirmation;
pub mod conversation;
pub mod conversation_ipc;
mod desktop_overlay;
pub mod dictation_ipc;
pub mod live_screen;
pub mod live_screen_ipc;
mod screen_consent;
pub mod speech;
pub mod speech_ipc;

#[cfg(test)]
mod tests {
    use crate::{
        conversation_ipc::{AskErrorCode, AskOutcome, AskRequest},
        dictation_ipc::DictationOutcome,
        live_screen::Delivery,
        live_screen_ipc::{AssistantMode, LiveStatus},
        speech::Language,
        speech_ipc::{SpeechModel, SpeechSettings},
    };
    use std::{fs, path::Path};
    use ts_rs::{Config, TS};

    #[test]
    fn bindings_match_rust() {
        let config = Config::default();
        check_bindings(
            "conversation",
            &[
                AskRequest::decl(&config),
                AskOutcome::decl(&config),
                AskErrorCode::decl(&config),
                AssistantMode::decl(&config),
                Delivery::decl(&config),
                LiveStatus::decl(&config),
            ],
        );
        check_bindings(
            "settings",
            &[
                Language::decl(&config),
                SpeechModel::decl(&config),
                SpeechSettings::decl(&config),
            ],
        );
        check_bindings("voice", &[DictationOutcome::decl(&config)]);
    }

    fn check_bindings(module: &str, declarations: &[String]) {
        let bindings = declarations
            .iter()
            .map(|declaration| format!("export {declaration}\n"))
            .collect::<Vec<_>>()
            .join("\n");
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../webview/src/{module}/{module}.generated.ts"));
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
