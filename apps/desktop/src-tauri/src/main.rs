use lookout_desktop::{
    click_ipc::{self, Clicks},
    conversation::Conversation,
    conversation_ipc, dictation_ipc,
    live_screen::LiveScreen,
    live_screen_ipc,
    speech::Dictation,
    speech_ipc,
};
use std::ffi::OsString;
use tauri::{Manager, Window, WindowEvent};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "--transcribe") {
        return transcribe(args);
    }
    run_app()
}

fn transcribe(mut args: impl Iterator<Item = OsString>) -> Result<(), Box<dyn std::error::Error>> {
    let model = args.next().ok_or("Missing speech model")?;
    let language = args.next().ok_or("Missing language")?;
    lookout_desktop::speech::transcribe::transcribe(
        std::path::Path::new(&model),
        language.to_str().ok_or("Invalid language")?,
    )
}

fn run_app() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .manage(speech_ipc::Download::default())
        .manage(Dictation::default())
        .manage(Conversation::default())
        .manage(Clicks::default())
        .manage(<LiveScreen>::default())
        .on_page_load(|webview, _| {
            webview.state::<LiveScreen>().stop(None);
            webview.state::<Clicks>().clear();
        })
        .manage(conversation_ipc::Agent::configured())
        .manage(conversation_ipc::LocalModel::configured())
        .on_window_event(stop_activity_on_window_event)
        .invoke_handler(tauri::generate_handler![
            click_ipc::review_input,
            conversation_ipc::agent_name,
            conversation_ipc::ask,
            conversation_ipc::ask_with_screen,
            conversation_ipc::ask_live,
            conversation_ipc::point_locally,
            live_screen_ipc::start_live,
            live_screen_ipc::stop_live,
            conversation_ipc::stop,
            conversation_ipc::dismiss_overlay,
            speech_ipc::speech_settings,
            speech_ipc::set_speech_language,
            speech_ipc::select_speech_model,
            speech_ipc::download_speech_model,
            speech_ipc::cancel_speech_download,
            speech_ipc::remove_speech_model,
            dictation_ipc::start_dictation,
            dictation_ipc::release_dictation,
            dictation_ipc::cancel_dictation,
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}

fn stop_activity_on_window_event(window: &Window, event: &WindowEvent) {
    if matches!(
        event,
        WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }
    ) {
        window.state::<LiveScreen>().stop(None);
        window.state::<Clicks>().clear();
        window.state::<Conversation>().cancel(None);
    }
    if matches!(
        event,
        WindowEvent::Focused(false) | WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }
    ) {
        window.state::<Dictation>().cancel();
    }
}
