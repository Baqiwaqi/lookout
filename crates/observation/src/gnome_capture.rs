use crate::png;
use anyhow::{Context, Result, ensure};
use lookout::Frame;
use std::time::Duration;
use tokio::{process::Command, time::timeout};

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(15);

pub(super) async fn capture() -> Result<(Frame, image::DynamicImage)> {
    let dir = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir()?;
    let path = dir.path().join("frame.png");
    let status = timeout(
        CAPTURE_TIMEOUT,
        Command::new("gnome-screenshot")
            .env_remove("LOOKOUT_API_KEY")
            .arg("-f")
            .arg(&path)
            .kill_on_drop(true)
            .status(),
    )
    .await
    .context("Capture timed out")?
    .context("Could not run gnome-screenshot")?;
    ensure!(status.success(), "Desktop capture failed");
    png::load_original(&path)
}
