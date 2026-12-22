use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, strip_shebang, tokenize};
use std::{ffi::OsStr, fs, io, path::Path};

fn lint_directory(root: &Path, directory: &Path, violations: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            if !is_skipped_directory(&entry.file_name()) {
                lint_directory(root, &path, violations)?;
            }
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            lint_file(root, &path, violations)?;
        }
    }
    Ok(())
}

fn is_skipped_directory(name: &OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(".git" | "target" | "node_modules" | "dist")
    )
}

fn lint_file(root: &Path, path: &Path, violations: &mut Vec<String>) -> io::Result<()> {
    let source = fs::read_to_string(path)?;
    let file = path.strip_prefix(root).unwrap().display();
    for (line, column) in comment_locations(&source) {
        violations.push(format!(
            "{file}:{line}:{column}: error[no-comments]: Remove the comment and express the intent in code."
        ));
    }
    Ok(())
}

fn comment_locations(source: &str) -> Vec<(usize, usize)> {
    let mut locations = Vec::new();
    let mut offset = strip_shebang(source).unwrap_or(0);
    let mut line = 1;
    let mut line_start = 0;
    for token in tokenize(&source[offset..], FrontmatterAllowed::Yes) {
        if matches!(
            token.kind,
            TokenKind::LineComment { .. } | TokenKind::BlockComment { .. }
        ) {
            let column = source[line_start..offset].chars().count() + 1;
            locations.push((line, column));
        }
        let end = offset + usize::try_from(token.len).unwrap();
        for (index, _) in source[offset..end].match_indices('\n') {
            line += 1;
            line_start = offset + index + 1;
        }
        offset = end;
    }
    locations
}

#[test]
fn rust_sources_have_no_comments() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut violations = Vec::new();
    lint_directory(&root, &root, &mut violations)?;
    violations.sort();
    assert!(violations.is_empty(), "\n{}", violations.join("\n"));
    Ok(())
}

#[test]
fn detects_line_block_and_doc_comments_at_their_start() {
    let source = [
        "//! crate",
        "/// function",
        "fn f() { /* nested /* block */",
        "*/ } // trailing",
        "/** outer */ /*! inner */",
        "é // unicode",
    ]
    .join("\n");
    assert_eq!(
        comment_locations(&source),
        [(1, 1), (2, 1), (3, 10), (4, 6), (5, 1), (5, 14), (6, 3)]
    );
}

#[test]
fn ignores_comment_markers_in_literals() {
    let source = r##"
        let url = "https://example.org";
        let escaped = "\"//";
        let raw = r#"a " /* b */"#;
        let bytes = b"//";
        let c_string = cr#"a " // b"#;
        let slash = '/';
    "##;
    assert!(comment_locations(source).is_empty());
}
