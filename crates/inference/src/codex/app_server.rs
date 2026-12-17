use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::process::Stdio;
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
};

pub(super) struct AppServer {
    next_id: u32,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    _process: Child,
    _directory: TempDir,
}

impl AppServer {
    pub(super) fn launch() -> Result<Self> {
        let mut command = Command::new("codex");
        command.args([
            "app-server",
            "--stdio",
            "-c",
            "web_search=\"disabled\"",
            "-c",
            "project_doc_max_bytes=0",
        ]);
        for feature in [
            "apps",
            "plugins",
            "shell_tool",
            "hooks",
            "computer_use",
            "browser_use",
            "image_generation",
            "memories",
            "unified_exec",
            "multi_agent",
        ] {
            command.args(["--disable", feature]);
        }
        Self::spawn(command)
    }

    pub(super) fn spawn(mut command: Command) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let mut child = command
            .current_dir(directory.path())
            .env_remove("LOOKOUT_API_KEY")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("Could not start Codex")?;
        Ok(Self {
            next_id: 1,
            input: child.stdin.take().context("Missing Codex stdin")?,
            output: BufReader::new(child.stdout.take().context("Missing Codex stdout")?).lines(),
            _process: child,
            _directory: directory,
        })
    }

    pub(super) async fn send(&mut self, message: Value) -> Result<()> {
        let mut data = serde_json::to_vec(&message)?;
        data.push(b'\n');
        self.input.write_all(&data).await?;
        Ok(())
    }

    pub(super) async fn receive(&mut self) -> Result<Value> {
        let line = self
            .output
            .next_line()
            .await?
            .context("Codex disconnected")?;
        Ok(serde_json::from_str(&line)?)
    }

    pub(super) async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"id":id, "method":method, "params":params}))
            .await?;
        loop {
            let message = self.receive().await?;
            if message.get("id").is_none() {
                continue;
            }
            ensure!(
                message["id"] == id && message.get("method").is_none(),
                "Unexpected Codex request"
            );
            return message
                .get("result")
                .cloned()
                .context("Codex request failed");
        }
    }
}
