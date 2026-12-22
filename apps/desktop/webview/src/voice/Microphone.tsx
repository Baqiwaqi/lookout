import * as React from "react";
import type { PushToTalk } from "./usePushToTalk";

type Pointer = { readonly pointerId: number };
type PointerPress = Pointer & {
  readonly isPrimary: boolean;
  readonly button: number;
  readonly currentTarget: { readonly setPointerCapture: (id: number) => void };
};

export function Microphone({ voice }: { readonly voice: PushToTalk }) {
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
