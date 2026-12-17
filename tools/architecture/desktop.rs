use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};
use std::{fs, io, path::Path};

fn ipc_reference(source: &str) -> Option<&str> {
    let mut rest = source;
    for token in tokenize(source, FrontmatterAllowed::No) {
        let (text, remaining) = rest.split_at(usize::try_from(token.len).unwrap());
        rest = remaining;
        if matches!(token.kind, TokenKind::Ident | TokenKind::RawIdent) {
            let name = text.strip_prefix("r#").unwrap_or(text);
            if matches!(name, "tauri" | "conversation_ipc" | "dictation_ipc")
                || name.starts_with("tauri_plugin_")
            {
                return Some(name);
            }
        }
    }
    None
}

#[test]
fn desktop_logic_is_independent_of_ipc() -> io::Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src-tauri/src");
    for module in ["conversation.rs", "dictation.rs", "local_speech.rs"] {
        let path = source.join(module);
        if path.try_exists()?
            && let Some(name) = ipc_reference(&fs::read_to_string(&path)?)
        {
            panic!("{module}: move the reference to {name} into an IPC module");
        }
    }
    Ok(())
}

#[test]
fn detects_ipc_imports_and_attributes_but_ignores_strings() {
    assert_eq!(ipc_reference("use tauri::State;"), Some("tauri"));
    assert_eq!(
        ipc_reference("#[tauri::command] fn ask() {}"),
        Some("tauri")
    );
    assert_eq!(
        ipc_reference("use crate::r#conversation_ipc::Reply;"),
        Some("conversation_ipc")
    );
    assert_eq!(ipc_reference(r#"let question = "What is tauri?";"#), None);
}
