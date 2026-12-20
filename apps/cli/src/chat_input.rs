use anyhow::{Result, bail, ensure};
use lookout_observation::Source;

pub(crate) const HELP: &str = r#"Enter a question for a text-only turn.
In a terminal, Ctrl+C cancels the active turn. At the prompt it exits.
/screen QUESTION       Allow one full desktop capture, including notifications.
/image PATH QUESTION   Allow one PNG. Quote paths with spaces.
/clear                 Forget the local conversation.
/quit                  Exit Lookout."#;

pub(crate) enum ChatInput<'a> {
    Empty,
    Help,
    Clear,
    Quit,
    Ask {
        question: &'a str,
        source: Option<Source>,
    },
}

pub(crate) fn parse(line: &str, interactive: bool) -> Result<ChatInput<'_>> {
    let line = line.trim();
    let (command, args) = split_first(line);
    match command {
        "" => Ok(ChatInput::Empty),
        "/help" if args.is_empty() => Ok(ChatInput::Help),
        "/clear" if args.is_empty() => Ok(ChatInput::Clear),
        "/quit" if args.is_empty() => Ok(ChatInput::Quit),
        "/screen" | "/image" if !interactive => {
            bail!("Image sharing requires an interactive terminal. Piped questions are text-only.")
        }
        "/screen" => screen_question(args),
        "/image" => image_question(args),
        _ if command.starts_with('/') => {
            bail!("Unknown or incomplete command. Type /help for commands.")
        }
        _ => Ok(ChatInput::Ask {
            question: line,
            source: None,
        }),
    }
}

fn split_first(input: &str) -> (&str, &str) {
    input
        .split_once(char::is_whitespace)
        .map_or((input, ""), |(first, rest)| (first, rest.trim_start()))
}

fn screen_question(args: &str) -> Result<ChatInput<'_>> {
    ensure!(!args.is_empty(), "Usage: /screen QUESTION");
    Ok(ChatInput::Ask {
        question: args,
        source: Some(Source::Desktop),
    })
}

fn image_question(args: &str) -> Result<ChatInput<'_>> {
    let (path, question) = image_args(args)?;
    Ok(ChatInput::Ask {
        question,
        source: Some(Source::File(path.into())),
    })
}

fn image_args(input: &str) -> Result<(&str, &str)> {
    let (path, question) = match input.chars().next() {
        Some(quote @ ('"' | '\'')) => split_quoted(&input[1..], quote)?,
        _ => split_first(input),
    };
    ensure!(
        !path.is_empty() && !question.is_empty(),
        "Usage: /image PATH QUESTION"
    );
    Ok((path, question))
}

fn split_quoted(input: &str, quote: char) -> Result<(&str, &str)> {
    let Some((path, rest)) = input.split_once(quote) else {
        bail!("Missing closing quote in the PNG path");
    };
    ensure!(
        rest.starts_with(char::is_whitespace),
        "Usage: /image PATH QUESTION"
    );
    Ok((path, rest.trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn only_the_current_question_gets_a_source() {
        assert!(matches!(
            parse("/screen  What changed?", true),
            Ok(ChatInput::Ask {
                question: "What changed?",
                source: Some(Source::Desktop)
            })
        ));
        assert!(matches!(
            parse("What about /screen?", true),
            Ok(ChatInput::Ask {
                question: "What about /screen?",
                source: None
            })
        ));
    }

    #[test]
    fn image_paths_stay_out_of_the_question() {
        for (line, expected) in [
            ("/image a.png Where is Save?", "a.png"),
            (
                r#"/image "my screenshot.png" Where is Save?"#,
                "my screenshot.png",
            ),
            (
                "/image 'my screenshot.png' Where is Save?",
                "my screenshot.png",
            ),
        ] {
            let Ok(ChatInput::Ask {
                question,
                source: Some(Source::File(path)),
            }) = parse(line, true)
            else {
                panic!("Failed to parse {line}");
            };
            assert_eq!(path, Path::new(expected));
            assert_eq!(question, "Where is Save?");
        }
    }

    #[test]
    fn reject_invalid_commands_locally() {
        for line in [
            "/screen ",
            "/screeen look",
            "/image",
            "/image a.png",
            "/image '' look",
            "/image 'a.png'look",
            "/image 'a.png look",
            "/clear look",
        ] {
            assert!(parse(line, true).is_err(), "{line}");
        }
    }

    #[test]
    fn piped_lines_cannot_grant_access() {
        for line in ["/screen look", "/image private.png look"] {
            assert!(parse(line, false).is_err());
        }
    }
}
