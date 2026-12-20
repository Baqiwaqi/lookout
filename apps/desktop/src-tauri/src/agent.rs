use lookout_inference::Chat;
use std::{env, ffi::OsStr, fs, os::unix::fs::PermissionsExt, path::Path};

const CHAT_SERVER: &str = "http://127.0.0.1:11434/v1";

pub enum Agent {
    Codex,
    Chat { server: String, model: Chat },
    Local { fallback: Option<Chat> },
    Unconfigured,
}

impl Agent {
    pub fn configured() -> Self {
        let chat = env::var_os("LOOKOUT_MODEL").map(|name| Self::chat(&name));
        let setting = match &chat {
            None => ChatModel::Unset,
            Some(Some(_)) => ChatModel::Usable,
            Some(None) => ChatModel::Broken,
        };
        match choose(
            env::var_os("LOOKOUT_AGENT").as_deref(),
            setting,
            env::var_os("PATH").is_some_and(|path| on_path(&path, "codex")),
        ) {
            Provider::Codex => Self::Codex,
            Provider::Chat => chat.flatten().unwrap_or(Self::Unconfigured),
            Provider::Local => Self::Local {
                fallback: local_fallback(),
            },
            Provider::Unconfigured => Self::Unconfigured,
        }
    }

    pub(crate) fn name(&self) -> Option<&'static str> {
        match self {
            Self::Codex => Some("Codex"),
            Self::Chat { .. } => Some("Chat"),
            Self::Local { .. } => Some("Local"),
            Self::Unconfigured => None,
        }
    }

    pub(crate) fn local(&self) -> bool {
        matches!(self, Self::Local { .. })
    }

    fn chat(name: &OsStr) -> Option<Self> {
        let name = name.to_str().filter(|name| !name.trim().is_empty())?;
        let server = env::var("LOOKOUT_BASE_URL").unwrap_or_else(|_| CHAT_SERVER.into());
        let model = Chat::new(&server, name.to_owned(), env::var("LOOKOUT_API_KEY").ok()).ok()?;
        Some(Self::Chat { server, model })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    Codex,
    Chat,
    Local,
    Unconfigured,
}

#[derive(Clone, Copy)]
enum ChatModel {
    Unset,
    Usable,
    Broken,
}

fn choose(agent: Option<&OsStr>, chat: ChatModel, codex_installed: bool) -> Provider {
    let Some(agent) = agent else {
        return match (chat, codex_installed) {
            (ChatModel::Usable, _) => Provider::Chat,
            (ChatModel::Broken, _) => Provider::Unconfigured,
            (ChatModel::Unset, true) => Provider::Codex,
            (ChatModel::Unset, false) => Provider::Local,
        };
    };
    match (agent.to_str(), chat) {
        (Some("codex"), _) => Provider::Codex,
        (Some("local"), _) => Provider::Local,
        (Some("chat"), ChatModel::Usable) => Provider::Chat,
        _ => Provider::Unconfigured,
    }
}

fn on_path(path: &OsStr, program: &str) -> bool {
    env::split_paths(path).any(|directory| executable(&directory.join(program)))
}

fn executable(file: &Path) -> bool {
    fs::metadata(file)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

fn local_fallback() -> Option<Chat> {
    let port = env::var("LOOKOUT_LOCAL_PORT").ok()?.parse::<u16>().ok()?;
    let key = env::var_os("LOOKOUT_LOCAL_KEY_FILE")
        .map(fs::read_to_string)
        .transpose()
        .ok()?;
    Chat::new(
        &format!("http://127.0.0.1:{port}/v1"),
        "qwen3-vl-4b".into(),
        key.map(|s| s.trim().to_owned()),
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsString, fs::Permissions, os::unix::ffi::OsStringExt};

    fn chosen(agent: Option<&str>, chat: ChatModel, codex_installed: bool) -> Provider {
        choose(agent.map(OsStr::new), chat, codex_installed)
    }

    #[test]
    fn a_named_agent_wins_over_the_other_settings() {
        for chat in [ChatModel::Unset, ChatModel::Usable, ChatModel::Broken] {
            for codex_installed in [false, true] {
                assert_eq!(
                    chosen(Some("codex"), chat, codex_installed),
                    Provider::Codex
                );
                assert_eq!(
                    chosen(Some("local"), chat, codex_installed),
                    Provider::Local
                );
            }
        }
    }

    #[test]
    fn the_chat_agent_needs_a_usable_model() {
        for codex_installed in [false, true] {
            assert_eq!(
                chosen(Some("chat"), ChatModel::Usable, codex_installed),
                Provider::Chat
            );
            for chat in [ChatModel::Unset, ChatModel::Broken] {
                assert_eq!(
                    chosen(Some("chat"), chat, codex_installed),
                    Provider::Unconfigured
                );
            }
        }
    }

    #[test]
    fn without_an_agent_a_chat_model_comes_first() {
        for codex_installed in [false, true] {
            assert_eq!(
                chosen(None, ChatModel::Usable, codex_installed),
                Provider::Chat
            );
            assert_eq!(
                chosen(None, ChatModel::Broken, codex_installed),
                Provider::Unconfigured
            );
        }
    }

    #[test]
    fn without_an_agent_or_model_codex_comes_before_local() {
        assert_eq!(chosen(None, ChatModel::Unset, true), Provider::Codex);
        assert_eq!(chosen(None, ChatModel::Unset, false), Provider::Local);
    }

    #[test]
    fn any_other_agent_is_unconfigured() {
        for agent in ["", "Codex", "openai", "local "] {
            assert_eq!(
                chosen(Some(agent), ChatModel::Usable, true),
                Provider::Unconfigured,
                "{agent}"
            );
        }
        let invalid = OsString::from_vec(vec![0xff]);
        assert_eq!(
            choose(Some(&invalid), ChatModel::Usable, true),
            Provider::Unconfigured
        );
    }

    #[test]
    fn an_unconfigured_agent_has_no_name() {
        assert_eq!(Agent::Codex.name(), Some("Codex"));
        assert_eq!(Agent::Local { fallback: None }.name(), Some("Local"));
        assert_eq!(Agent::Unconfigured.name(), None);
    }

    #[test]
    fn only_an_executable_file_on_the_path_counts() {
        let plain = tempfile::tempdir().unwrap();
        fs::write(plain.path().join("codex"), "").unwrap();
        let nested = tempfile::tempdir().unwrap();
        fs::create_dir(nested.path().join("codex")).unwrap();
        let installed = tempfile::tempdir().unwrap();
        let program = installed.path().join("codex");
        fs::write(&program, "").unwrap();
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
        let path = |directories: &[&Path]| env::join_paths(directories).unwrap();

        assert!(!on_path(OsStr::new(""), "codex"));
        assert!(!on_path(&path(&[plain.path(), nested.path()]), "codex"));
        assert!(on_path(
            &path(&[plain.path(), nested.path(), installed.path()]),
            "codex"
        ));
        assert!(!on_path(&path(&[installed.path()]), "codex-cli"));
    }
}
