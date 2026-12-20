type VoiceStatus = "idle" | "listening" | "transcribing";

type HintState = {
  readonly pending: boolean;
  readonly phase: number | null;
  readonly voice: VoiceStatus;
  readonly canDictate: boolean;
};

export function composerHint({ pending, phase, voice, canDictate }: HintState) {
  if (voice === "listening") return "Listening… Release to transcribe · Esc to cancel";
  if (voice === "transcribing") return "Transcribing… Esc to cancel";
  if (pending)
    return phase === null ? "Working… Esc to stop" : `Step ${phase} of up to 25 · Esc to stop`;
  return canDictate
    ? "Enter to send · Hold F8 to talk"
    : "Enter to send · Choose a speech model in settings to talk with F8";
}
