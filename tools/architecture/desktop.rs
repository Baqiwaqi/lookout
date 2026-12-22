use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn desktop_logic_modules(source: &Path) -> io::Result<Vec<PathBuf>> {
    let mut modules = vec![
        source.join("conversation.rs"),
        source.join("click_confirmation.rs"),
        source.join("applications.rs"),
    ];
    for entry in source.join("speech").read_dir()? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            modules.push(path);
        }
    }
    Ok(modules)
}

fn ipc_reference(source: &str) -> Option<&str> {
    let mut rest = source;
    for token in tokenize(source, FrontmatterAllowed::No) {
        let (text, remaining) = rest.split_at(usize::try_from(token.len).unwrap());
        rest = remaining;
        if matches!(token.kind, TokenKind::Ident | TokenKind::RawIdent) {
            let name = text.strip_prefix("r#").unwrap_or(text);
            if is_ipc_name(name) {
                return Some(name);
            }
        }
    }
    None
}

fn is_ipc_name(name: &str) -> bool {
    name == "tauri" || name.ends_with("_ipc") || name.starts_with("tauri_plugin_")
}

#[test]
fn desktop_logic_is_independent_of_ipc() -> io::Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src-tauri/src");
    for path in desktop_logic_modules(&source)? {
        if path.try_exists()?
            && let Some(name) = ipc_reference(&fs::read_to_string(&path)?)
        {
            panic!(
                "{}: move the reference to {name} into an IPC module",
                path.display()
            );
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
