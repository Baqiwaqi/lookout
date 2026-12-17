use std::{
    io::{self, Read},
    path::Path,
};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

pub fn transcribe(model: &Path, language: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(super::max_audio_bytes())
        .read_to_end(&mut bytes)?;
    let samples = decode_pcm(&bytes);
    if samples.iter().all(|sample| *sample == 0.0) {
        return Ok(());
    }

    let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())?;
    let mut state = context.create_state()?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(language));
    params.set_translate(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_suppress_nst(true);
    state.full(params, &samples)?;
    for segment in state.as_iter() {
        print!("{segment}");
    }
    Ok(())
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
}
