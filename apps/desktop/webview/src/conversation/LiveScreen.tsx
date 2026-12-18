import * as React from "react";
import { startLive, stopLive } from "./conversation.ipc";
import type { LiveStatus } from "./conversation.generated";

export function useLiveScreen(local: boolean, invalidateClick: () => void) {
  const active = React.useRef<number | null>(null);
  const [ready, setReady] =
    React.useState<Readonly<{ id: number; seconds: number; direct: boolean }>>();
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");

  function finish(message: string) {
    invalidateClick();
    active.current = null;
    setReady(undefined);
    setBusy(false);
    setError(message);
  }

  function start() {
    invalidateClick();
    setBusy(true);
    setError("");
    const session = startLive(local, (status: Readonly<LiveStatus>) => {
      if (active.current !== session.id) return;
      if (status.kind === "ready") {
        setReady({ id: session.id, seconds: status.seconds, direct: status.direct });
        setBusy(false);
      } else {
        finish(status.kind === "failed" ? "Live screen stopped. Capture failed." : "");
      }
    });
    active.current = session.id;
    session.started
      .then((accepted) => {
        if (!accepted && active.current === session.id) finish("");
      })
      .catch((reason: unknown) => {
        if (active.current === session.id)
          finish(typeof reason === "string" ? reason : "Could not start Live screen.");
      });
  }

  function stop() {
    const id = active.current;
    if (id === null) return;
    stopLive(id).catch(() => {
      if (active.current === id) setError("Close Lookout to stop sharing.");
    });
  }

  return { ready, busy, error, start, stop };
}

export type Live = Readonly<ReturnType<typeof useLiveScreen>>;

export function LiveScreen({ live }: { readonly live: Live }) {
  if (!live.ready) {
    return (
      <button
        type="button"
        className="live"
        disabled={live.busy}
        onClick={live.start}
        title="Use the latest screen for questions for up to 10 minutes"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <rect x="2" y="4" width="20" height="14" rx="2" />
          <path d="M12 18v3m-4 0h8" />
        </svg>
        {live.busy ? "Starting…" : "Live screen"}
      </button>
    );
  }
  const { seconds } = live.ready;
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  return (
    <button
      type="button"
      className="live sharing"
      onClick={live.stop}
      aria-label="Stop sharing"
      title="Stop sharing your desktop"
    >
      Live {time} <strong>Stop</strong>
    </button>
  );
}
