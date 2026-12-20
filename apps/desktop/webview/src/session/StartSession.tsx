import * as React from "react";
import { consent, unconfigured } from "./sessionState";
import type { Session } from "./useSession";
import "./session.css";

type Props = {
  readonly session: Session;
  readonly fit: (height: number) => void;
};

const idleHeight = 132;

function useStartFocus(starting: boolean) {
  const button = React.useRef<HTMLButtonElement>(null);
  React.useLayoutEffect(() => {
    if (!starting) button.current?.focus();
  }, [starting]);
  return button;
}

export function StartSession({ session, fit }: Props) {
  const button = useStartFocus(session.starting);
  React.useEffect(() => {
    fit(idleHeight);
  }, [fit]);
  const { notice } = session;
  return (
    <section className="start" aria-label="Session">
      <img src="/lookout.svg" alt="" width="64" height="50" />
      <button
        ref={button}
        type="button"
        className="primary"
        disabled={session.starting || unconfigured(session.agent)}
        onClick={session.start}
      >
        Start session
      </button>
      <p>{session.starting ? "Confirm in the dialog to start." : consent(session.agent)}</p>
      {notice && <p role={notice.failed ? "alert" : "status"}>{notice.text}</p>}
    </section>
  );
}
