import * as React from "react";
import { startDictation } from "./voice.ipc";

type Trigger = "F8" | number;
type Dictation = {
  readonly trigger: Trigger;
  readonly recording: ReturnType<typeof startDictation>;
  released: boolean;
};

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
    if (hold?.trigger !== trigger || hold.released) return;
    hold.released = true;
    setStatus("transcribing");
    hold.recording.release();
  }

  function cancel(pointer?: number) {
    if (pointer !== undefined && (active.current?.trigger !== pointer || active.current.released))
      return;
    active.current?.recording.cancel();
    active.current = null;
    setStatus("idle");
    setError("");
  }

  useShortcut(press, release, cancel);

  return {
    press,
    release,
    cancel,
    status,
    error,
    clearError(this: void) {
      setError("");
    },
  };
}

type ShortcutEvent = Readonly<
  Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey" | "repeat">
> & {
  readonly preventDefault: () => void;
};

function useShortcut(
  press: (key: Trigger) => void,
  release: (key: Trigger) => void,
  cancel: () => void,
) {
  const start = React.useEffectEvent(press);
  const stop = React.useEffectEvent(release);
  const abort = React.useEffectEvent(() => {
    cancel();
  });
  React.useEffect(() => {
    function keyDown(event: ShortcutEvent) {
      if (event.key === "Escape") abort();
      if (event.key !== "F8" || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey)
        return;
      event.preventDefault();
      if (!event.repeat) start("F8");
    }

    function keyUp(event: { readonly key: string }) {
      if (event.key === "F8") stop("F8");
    }

    window.addEventListener("keydown", keyDown);
    window.addEventListener("keyup", keyUp);
    window.addEventListener("blur", abort);
    window.addEventListener("pagehide", abort);
    return () => {
      window.removeEventListener("keydown", keyDown);
      window.removeEventListener("keyup", keyUp);
      window.removeEventListener("blur", abort);
      window.removeEventListener("pagehide", abort);
      abort();
    };
  }, []);
}

type Pointer = { readonly pointerId: number };
type PointerPress = Pointer & {
  readonly isPrimary: boolean;
  readonly button: number;
  readonly currentTarget: { readonly setPointerCapture: (id: number) => void };
};

export function Microphone({
  voice,
}: {
  readonly voice: Readonly<ReturnType<typeof usePushToTalk>>;
}) {
  return (
    <button
      type="button"
      className="microphone"
      aria-label="Hold to dictate"
      aria-keyshortcuts="F8"
      aria-pressed={voice.status === "listening"}
      title="Hold to dictate (F8)"
      onPointerDown={({ isPrimary, button, currentTarget, pointerId }: PointerPress) => {
        if (!isPrimary || button !== 0) return;
        currentTarget.setPointerCapture(pointerId);
        voice.press(pointerId);
      }}
      onPointerUp={({ pointerId }: Pointer) => {
        voice.release(pointerId);
      }}
      onPointerCancel={({ pointerId }: Pointer) => {
        voice.cancel(pointerId);
      }}
      onLostPointerCapture={({ pointerId }: Pointer) => {
        voice.cancel(pointerId);
      }}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="9" y="3" width="6" height="12" rx="3" />
        <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
      </svg>
    </button>
  );
}
