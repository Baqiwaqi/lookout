pub mod agent;
mod applications;
mod atspi_text;
pub mod click_confirmation;
pub mod click_ipc;
pub mod conversation;
pub mod conversation_ipc;
mod desktop_overlay;
pub mod dictation_ipc;
pub mod live_screen;
pub mod live_screen_ipc;
mod screen_consent;
mod screen_ipc;
pub mod speech;
pub mod speech_ipc;
pub mod window_dock;
mod x11_click;
mod x11_keys;
mod x11_layout;

#[cfg(test)]
mod tests {
    use crate::{
        click_ipc::InputAction,
        conversation_ipc::{AgentInfo, AskErrorCode, AskOutcome, AskRequest, TaskEnding},
        dictation_ipc::DictationOutcome,
        live_screen_ipc::LiveStatus,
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
                TaskEnding::decl(&config),
                LiveStatus::decl(&config),
                InputAction::decl(&config),
                AgentInfo::decl(&config),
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
