use std::{
    io::{self, Read},
    path::Path,
};
use transcribe_cpp::{Model, RunOptions};

pub fn transcribe(model: &Path, language: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(super::max_audio_bytes())
        .read_to_end(&mut bytes)?;
    let samples = decode_pcm(&bytes);
    if samples.iter().all(|sample| *sample == 0.0) {
        return Ok(());
    }

    let mut session = Model::load(model)?.session()?;
    let options = run_options(language);
    let transcript = session.run(&samples, &options)?;
    print!("{}", transcript.text);
    Ok(())
}

fn run_options(language: &str) -> RunOptions {
    RunOptions {
        language: language_hint(language),
        ..Default::default()
    }
}

fn language_hint(language: &str) -> Option<String> {
    (!language.is_empty() && language != "auto").then(|| language.to_owned())
}

fn decode_pcm(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_samples_are_signed_little_endian_and_normalized() {
        assert_eq!(decode_pcm(&[0, 128, 0, 0, 0, 64]), [-1.0, 0.0, 0.5]);
    }

    #[test]
    fn auto_or_empty_language_omits_the_language_hint() {
        assert_eq!(run_options("auto").language, None);
        assert_eq!(run_options("").language, None);
        assert_eq!(run_options("nl").language.as_deref(), Some("nl"));
        assert_eq!(run_options("en").language.as_deref(), Some("en"));
    }
}
