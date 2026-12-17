import { Channel, invoke } from "@tauri-apps/api/core";
import type { Language, SpeechSettings } from "./settings.generated";

export function speechSettings() {
  return invoke<SpeechSettings>("speech_settings");
}

export function changeLanguage(language: Language) {
  return invoke<void>("set_speech_language", { language });
}

export function selectModel(id: string) {
  return invoke<void>("select_speech_model", { id });
}

export function removeModel(id: string) {
  return invoke<void>("remove_speech_model", { id });
}

export function downloadModel(id: string, report: (percent: number) => void) {
  const progress = new Channel<number>(report);
  return invoke<void>("download_speech_model", { id, progress });
}

export function cancelDownload() {
  return invoke<void>("cancel_speech_download");
}
