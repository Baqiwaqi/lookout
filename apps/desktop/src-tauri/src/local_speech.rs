use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::watch,
    time::timeout,
};

const SAMPLE_RATE: u32 = 16_000;
const BYTES_PER_SECOND: u32 = SAMPLE_RATE * 2;
const RECORDING_LIMIT: Duration = Duration::from_secs(60);
const TOO_LONG: &str = "Recording stopped after one minute.";
const TOO_SHORT: &str = "Hold a little longer to speak.";
const MICROPHONE_ERROR: &str = "Check your microphone and parec.";
const TRANSCRIPTION_ERROR: &str = "Check whisper-cli and your speech model.";

pub async fn dictate(
    model: &Path,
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

    let mut whisper = Command::new("whisper-cli");
    whisper
        .arg("-m")
        .arg(model)
        .args(["-l", "auto", "-nt", "-np", "-f", "-"]);
    tokio::select! {
        biased;
        _ = released.changed() => Err("Dictation cancelled."),
        result = timeout(Duration::from_secs(60), transcribe(whisper, audio)) =>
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
    let limit = RECORDING_LIMIT.as_secs() * u64::from(BYTES_PER_SECOND);
    let mut source = child.stdout.take().ok_or(MICROPHONE_ERROR)?.take(limit);
    let mut samples = Vec::new();
    loop {
        tokio::select! {
            biased;
            result = released.changed() => {
                result.map_err(|_| "Dictation cancelled.")?;
                break;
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
    child.kill().await.map_err(|_| MICROPHONE_ERROR)?;
    samples.truncate(samples.len() / 2 * 2);
    if samples.is_empty() {
        return Err(TOO_SHORT);
    }
    Ok(samples)
}

fn wav_header(size: u32) -> Vec<u8> {
    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((36 + size).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16_u32.to_le_bytes());
    header.extend(1_u16.to_le_bytes());
    header.extend(1_u16.to_le_bytes());
    header.extend(SAMPLE_RATE.to_le_bytes());
    header.extend(BYTES_PER_SECOND.to_le_bytes());
    header.extend(2_u16.to_le_bytes());
    header.extend(16_u16.to_le_bytes());
    header.extend(b"data");
    header.extend(size.to_le_bytes());
    header
}

async fn transcribe(mut whisper: Command, samples: Vec<u8>) -> Result<String, &'static str> {
    let mut child = whisper
        .env_remove("LOOKOUT_API_KEY")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| TRANSCRIPTION_ERROR)?;
    let mut input = child.stdin.take().ok_or(TRANSCRIPTION_ERROR)?;
    let size = u32::try_from(samples.len()).map_err(|_| TRANSCRIPTION_ERROR)?;
    input
        .write_all(&wav_header(size))
        .await
        .map_err(|_| TRANSCRIPTION_ERROR)?;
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
    async fn local_transcription_receives_mono_wav_and_returns_only_text() {
        let mut whisper = Command::new("python3");
        whisper.args([
            "-c",
            r#"
import sys, wave
with wave.open(sys.stdin.buffer, 'rb') as audio:
    assert audio.getnchannels() == 1
    assert audio.getsampwidth() == 2
    assert audio.getframerate() == 16000
    assert audio.getnframes() == 16000
    assert audio.readframes(16000) == bytes(32000)
print('  Where is\n    the button?')
"#,
        ]);
        let result = transcribe(whisper, vec![0; 32000]).await;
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
