use super::{Language, RECORDING_LIMIT, SAMPLE_RATE, max_audio_bytes};
use std::{env, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, Take},
    process::{ChildStdout, Command},
    sync::watch,
    time::timeout,
};

const TOO_LONG: &str = "Recording stopped after one minute.";
const TOO_SHORT: &str = "Hold a little longer to speak.";
const MICROPHONE_ERROR: &str = "Check your microphone and parec.";
const TRANSCRIPTION_ERROR: &str = "Could not transcribe. Check the selected speech model.";

pub(crate) async fn dictate(
    model: &Path,
    language: Language,
    mut released: watch::Receiver<bool>,
) -> Result<String, &'static str> {
    let mut microphone = Command::new("parec");
    microphone.args([
        "--raw",
        "--format=s16le",
        "--channels=1",
        "--latency-msec=30",
        "--client-name=Lookout",
    ]);
    microphone.arg(format!("--rate={SAMPLE_RATE}"));

    let audio = timeout(RECORDING_LIMIT, record(microphone, &mut released))
        .await
        .map_err(|_| TOO_LONG)??;

    let mut worker = Command::new(env::current_exe().map_err(|_| TRANSCRIPTION_ERROR)?);
    worker.arg("--transcribe").arg(model).arg(language.code());
    tokio::select! {
        biased;
        _ = released.changed() => Err("Dictation cancelled."),
        result = timeout(Duration::from_secs(60), transcribe(worker, audio)) =>
            result.map_err(|_| "Transcription timed out.")?,
    }
}

async fn record(
    mut microphone: Command,
    released: &mut watch::Receiver<bool>,
) -> Result<Vec<u8>, &'static str> {
    if released.has_changed().unwrap_or(true) {
        return Err(TOO_SHORT);
    }
    let mut child = microphone
        .env_remove("LOOKOUT_API_KEY")
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MICROPHONE_ERROR)?;
    let mut source = child
        .stdout
        .take()
        .ok_or(MICROPHONE_ERROR)?
        .take(max_audio_bytes());
    let mut samples = read_until_released(&mut source, released).await?;
    child.kill().await.map_err(|_| MICROPHONE_ERROR)?;
    samples.truncate(samples.len() / 2 * 2);
    if samples.is_empty() {
        return Err(TOO_SHORT);
    }
    Ok(samples)
}

async fn read_until_released(
    source: &mut Take<ChildStdout>,
    released: &mut watch::Receiver<bool>,
) -> Result<Vec<u8>, &'static str> {
    let mut samples = Vec::new();
    loop {
        tokio::select! {
            biased;
            result = released.changed() => {
                result.map_err(|_| "Dictation cancelled.")?;
                return Ok(samples);
            }
            read = source.read_buf(&mut samples) => {
                if read.map_err(|_| MICROPHONE_ERROR)? == 0 {
                    return Err(MICROPHONE_ERROR);
                }
                if source.limit() == 0 {
                    return Err(TOO_LONG);
                }
            }
        }
    }
}

async fn transcribe(mut worker: Command, samples: Vec<u8>) -> Result<String, &'static str> {
    let mut child = worker
        .env_remove("LOOKOUT_API_KEY")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| TRANSCRIPTION_ERROR)?;
    let mut input = child.stdin.take().ok_or(TRANSCRIPTION_ERROR)?;
    input
        .write_all(&samples)
        .await
        .map_err(|_| TRANSCRIPTION_ERROR)?;
    drop(input);

    let output = child
        .wait_with_output()
        .await
        .map_err(|_| TRANSCRIPTION_ERROR)?;
    if !output.status.success() {
        return Err(TRANSCRIPTION_ERROR);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| TRANSCRIPTION_ERROR)?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("No speech detected.");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelling_a_held_recording_stops_waiting_for_more_audio() {
        let (held, mut released) = watch::channel(false);
        let mut microphone = Command::new("sleep");
        microphone.arg("10");
        let recording = timeout(Duration::from_secs(2), record(microphone, &mut released));
        let (result, ()) = tokio::join!(biased; recording, async { drop(held) });
        assert_eq!(result.unwrap(), Err("Dictation cancelled."));
    }

    #[tokio::test]
    async fn sends_raw_audio_to_the_worker_and_returns_only_text() {
        let mut worker = Command::new("sh");
        worker.args([
            "-c",
            r#"test "$(wc -c)" = 32000 && printf '  Where is\n the button?'"#,
        ]);
        let result = transcribe(worker, vec![0; 32000]).await;
        assert_eq!(result.unwrap(), "Where is the button?");
    }

    #[tokio::test]
    async fn empty_or_failed_transcripts_never_become_drafts() {
        let mut empty = Command::new("sh");
        empty.args(["-c", "cat >/dev/null"]);
        assert_eq!(
            transcribe(empty, vec![0; 2]).await,
            Err("No speech detected.")
        );
        let mut failed = Command::new("sh");
        failed.args(["-c", "cat >/dev/null; echo partial; exit 1"]);
        assert!(transcribe(failed, vec![0; 2]).await.is_err());
    }
}
