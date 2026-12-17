import { Channel, invoke } from "@tauri-apps/api/core";
import type { DictationOutcome } from "./voice.generated";

export function startDictation(onOutcome: (outcome: Readonly<DictationOutcome>) => void) {
  const outcome = new Channel<DictationOutcome>(onOutcome);
  const started = invoke<void>("start_dictation", { outcome });

  function failed(error: unknown) {
    const message = typeof error === "string" ? error : "Could not control the microphone.";
    onOutcome({ kind: "failed", message });
  }

  started.catch(failed);
  return {
    release() {
      started.then(() => invoke("release_dictation", { id: outcome.id })).catch(failed);
    },
    cancel() {
      started.then(() => invoke("cancel_dictation", { id: outcome.id })).catch(failed);
    },
  };
}
