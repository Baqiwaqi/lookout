use lookout_desktop::{dictation::Dictation, dictation_ipc};
use tauri::{Manager, WindowEvent};

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(Dictation::default())
        .on_window_event(|window, event| {
            if matches!(
                event,
                WindowEvent::Focused(false)
                    | WindowEvent::Destroyed
                    | WindowEvent::CloseRequested { .. }
            ) {
                window.state::<Dictation>().cancel();
            }
        })
        .invoke_handler(tauri::generate_handler![
            dictation_ipc::start_dictation,
            dictation_ipc::release_dictation,
            dictation_ipc::cancel_dictation,
        ])
        .run(tauri::generate_context!())
}
