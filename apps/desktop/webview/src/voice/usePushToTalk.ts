import * as React from "react";
import { useShortcut, type Trigger } from "./useShortcut";
import { startDictation } from "./voice.ipc";

type Dictation = {
  readonly trigger: Trigger;
  readonly recording: ReturnType<typeof startDictation>;
  released: boolean;
};

function holding(
  dictation: Readonly<Pick<Dictation, "trigger" | "released">> | null,
  trigger: Trigger,
): dictation is Dictation {
  return dictation?.trigger === trigger && !dictation.released;
}

export function usePushToTalk(onTranscript: (text: string) => void, disabled: boolean) {
  const active = React.useRef<Dictation | null>(null);
  const [status, setStatus] = React.useState<"idle" | "listening" | "transcribing">("idle");
  const [error, setError] = React.useState("");

  function press(trigger: Trigger) {
    if (disabled || active.current) return;
    setError("");
    setStatus("listening");
    const recording = startDictation((outcome) => {
      if (active.current?.recording !== recording) return;
      active.current = null;
      setStatus("idle");
      if (outcome.kind === "failed") setError(outcome.message);
      if (outcome.kind === "transcript") onTranscript(outcome.text);
    });
    active.current = { trigger, recording, released: false };
  }

  function release(trigger: Trigger) {
    const hold = active.current;
    if (!holding(hold, trigger)) return;
    hold.released = true;
    setStatus("transcribing");
    hold.recording.release();
  }

  function cancel(pointer?: number) {
    if (pointer !== undefined && !holding(active.current, pointer)) return;
    active.current?.recording.cancel();
    active.current = null;
    setStatus("idle");
    setError("");
  }

  function clearError() {
    setError("");
  }

  useShortcut(press, release, cancel);
  return { press, release, cancel, status, error, clearError };
}

export type PushToTalk = Readonly<ReturnType<typeof usePushToTalk>>;
