import * as React from "react";
import type { AskOutcome } from "./conversation.generated";
import { ask } from "./conversation.ipc";
import { askError, isFinal, phaseOf } from "./conversationState";

type Outcome = Readonly<AskOutcome>;

export function useRequest(session: number, onOutcome: (outcome: Outcome) => void) {
  const active = React.useRef<ReturnType<typeof ask> | null>(null);
  const [pending, setPending] = React.useState(false);
  const [phase, setPhase] = React.useState<number | null>(null);
  const [error, setError] = React.useState("");
  useStopOnUnmount(active);

  function settle(outcome: Outcome, onAnswered: () => void) {
    active.current = null;
    setPending(false);
    setPhase(null);
    setError(askError(outcome));
    if (outcome.kind === "answer") onAnswered();
  }

  function trackPhase(outcome: Outcome) {
    const step = phaseOf(outcome);
    if (step !== null) setPhase(step);
  }

  function send(question: string, onAnswered: () => void) {
    if (active.current) return false;
    setError("");
    setPending(true);
    const stop = ask({ question }, session, (outcome) => {
      if (active.current !== stop) return;
      onOutcome(outcome);
      if (isFinal(outcome)) settle(outcome, onAnswered);
      else trackPhase(outcome);
    });
    active.current = stop;
    return true;
  }

  function cancel() {
    active.current?.().catch(() => {
      setError("Could not stop the request.");
    });
  }

  return { pending, phase, error, setError, send, cancel };
}

export type Request = Readonly<ReturnType<typeof useRequest>>;

function useStopOnUnmount(active: Readonly<React.RefObject<ReturnType<typeof ask> | null>>) {
  React.useEffect(
    () => () => {
      active.current?.().catch(() => null);
    },
    [active],
  );
}
