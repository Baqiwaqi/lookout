mod chat_input;

use anyhow::Result;
use chat_input::ChatInput;
use clap::Parser;
use lookout::{Reply, Session, TurnEvent};
use lookout_inference::Chat;
use lookout_observation::{Source, mark};
use std::{
    io::{self, IsTerminal},
    path::{Path, PathBuf},
};
use tokio::sync::mpsc;

#[derive(Parser)]
#[command(about = "Ask a read-only desktop assistant a question")]
struct Args {
    #[arg(
        required_unless_present = "chat",
        help = "Opening question (required unless --chat is used)"
    )]
    question: Option<String>,
    #[arg(
        long,
        help = "Ask follow-ups. In a terminal, use /screen or /image for one turn and /help for commands"
    )]
    chat: bool,
    #[arg(long, help = "Show turn progress on stderr")]
    progress: bool,
    #[arg(
        long,
        env = "LOOKOUT_BASE_URL",
        default_value = "http://127.0.0.1:11434/v1"
    )]
    base_url: String,
    #[arg(long, env = "LOOKOUT_MODEL")]
    model: String,
    #[arg(
        long,
        conflicts_with = "image",
        requires = "question",
        help = "Allow one full desktop capture for the command-line question only"
    )]
    screen: bool,
    #[arg(
        long,
        requires = "question",
        help = "Allow the model to inspect this PNG for the command-line question only"
    )]
    image: Option<PathBuf>,
    #[arg(
        long,
        requires = "question",
        help = "Save a marked PNG if the model points to something (never overwrites)"
    )]
    output: Option<PathBuf>,
}

fn display(text: &str) {
    println!(
        "{}",
        text.chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect::<String>()
    );
}

fn display_reply(reply: Reply, output: Option<&Path>) -> Result<()> {
    match reply {
        Reply::Answer(text) => display(&text),
        Reply::Highlight { frame, point, text } => {
            display(&text);
            println!(
                "({}, {}) in {} × {}",
                point.x, point.y, frame.width, frame.height
            );
            if let Some(path) = output {
                mark(frame, &point, path)?;
            }
        }
    }
    Ok(())
}

fn show_progress(event: TurnEvent) {
    let message = match event {
        TurnEvent::Started => "Starting turn",
        TurnEvent::AskingModel { with_image: false } => "Asking model",
        TurnEvent::Capturing => "Reading image",
        TurnEvent::AskingModel { with_image: true } => "Asking model with image",
        TurnEvent::Completed => "Turn completed",
        TurnEvent::Failed => "Turn failed",
        TurnEvent::Cancelled => "Turn cancelled",
    };
    eprintln!("{message}");
}

fn spawn_stdin_reader() -> mpsc::Receiver<io::Result<String>> {
    let (sender, receiver) = mpsc::channel(1);
    std::thread::spawn(move || {
        for line in io::stdin().lines() {
            if sender.blocking_send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

async fn run(args: Args) -> Result<()> {
    let model = Chat::new(
        &args.base_url,
        args.model,
        std::env::var("LOOKOUT_API_KEY").ok(),
    )?;
    let mut session = Session::default();
    let progress = |event| {
        if args.progress {
            show_progress(event);
        }
    };
    if let Some(question) = args.question {
        let source = if args.screen {
            Some(Source::Desktop)
        } else {
            args.image.map(Source::File)
        };
        let reply = session
            .ask(&model, source.as_ref(), &question, progress)
            .await?;
        display_reply(reply, args.output.as_deref())?;
    }
    if !args.chat {
        return Ok(());
    }

    let interactive = io::stdin().is_terminal();
    if interactive {
        eprintln!("Type /help for commands. Questions are text-only by default.");
    }
    let mut lines = spawn_stdin_reader();
    loop {
        if interactive {
            eprint!("You> ");
        }
        let Some(line) = lines.recv().await else {
            break;
        };
        let line = line?;
        let result = match chat_input::parse(&line, interactive) {
            Ok(ChatInput::Empty) => continue,
            Ok(ChatInput::Quit) => break,
            Ok(ChatInput::Help) => {
                eprintln!("{}", chat_input::HELP);
                continue;
            }
            Ok(ChatInput::Clear) => {
                session = Session::default();
                if interactive {
                    eprintln!("History cleared");
                }
                continue;
            }
            Ok(ChatInput::Ask { question, source }) => {
                session
                    .ask(&model, source.as_ref(), question, progress)
                    .await
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(reply) => display_reply(reply, None)?,
            Err(error) if interactive => eprintln!("Error: {error:#}"),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    tokio::select! {
        biased;
        signal = tokio::signal::ctrl_c() => {
            signal?;
            anyhow::bail!("Cancelled")
        }
        result = run(args) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_options_require_an_explicit_opening_question() {
        for options in [
            vec!["--screen"],
            vec!["--image", "input.png"],
            vec!["--output", "marked.png"],
        ] {
            let args = ["lookout", "--model", "fixture", "--chat"]
                .into_iter()
                .chain(options);
            assert!(matches!(
                Args::try_parse_from(args),
                Err(error) if error.kind() == clap::error::ErrorKind::MissingRequiredArgument
            ));
        }
    }
}
