import * as React from "react";
import { countdown, stepsNote } from "./sessionState";
import type { Session } from "./useSession";

export function SessionStatus({ session }: { readonly session: Session }) {
  if (session.live === null) return null;
  const name = session.agent?.name ?? null;
  const note = stepsNote(session.live.asks);
  return (
    <div className="session-status">
      <span className="live-dot" aria-hidden="true" />
      <span>{session.local ? "On this PC" : "Screen shared"}</span>
      {name !== null && <span className="agent">{name}</span>}
      {note && (
        <span className="steps-note" title={note.title}>
          {note.label}
        </span>
      )}
      <time aria-label="Time left">{countdown(session.live.seconds)}</time>
      <button type="button" onClick={session.end}>
        End
      </button>
    </div>
  );
}
