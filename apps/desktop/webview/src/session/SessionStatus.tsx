import * as React from "react";
import { countdown } from "./sessionState";
import type { Session } from "./useSession";

export function SessionStatus({ session }: { readonly session: Session }) {
  if (session.live === null) return null;
  const local = session.agent?.local === true;
  const name = session.agent?.name ?? null;
  return (
    <div className="session-status">
      <span className="live-dot" aria-hidden="true" />
      <span>{local ? "On this PC" : "Screen shared"}</span>
      {name !== null && <span className="agent">{name}</span>}
      <time aria-label="Time left">{countdown(session.live.seconds)}</time>
      <button type="button" onClick={session.end}>
        End
      </button>
    </div>
  );
}
