pub(crate) mod catalog;
mod dictation;
pub(crate) mod download;
mod preferences;
mod push_to_talk;
pub mod transcribe;

pub use dictation::Dictation;
pub use preferences::Language;
pub(crate) use preferences::Preferences;
pub(crate) use push_to_talk::dictate;

const SAMPLE_RATE: u32 = 16_000;
const RECORDING_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
fn max_audio_bytes() -> u64 {
    RECORDING_LIMIT.as_secs() * u64::from(SAMPLE_RATE) * 2
}
