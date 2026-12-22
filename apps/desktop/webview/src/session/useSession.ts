import * as React from "react";
import type { AgentInfo, LiveStatus } from "../conversation/conversation.generated";
import { agent, startLive, stopLive } from "./session.ipc";
import { endNotice, startFailure, type Notice } from "./sessionState";

const endFailure: Notice = {
  text: "Could not end the session. Close Lookout to stop sharing.",
  failed: true,
};

type Live = { readonly id: number; readonly seconds: number; readonly asks: boolean };

function useAgent() {
  const [info, setInfo] = React.useState<Readonly<AgentInfo> | null>(null);
  React.useEffect(() => {
    agent()
      .then(setInfo)
      .catch(() => null);
  }, []);
  return info;
}

function useLive() {
  const active = React.useRef<number | null>(null);
  const requested = React.useRef(false);
  const [live, setLive] = React.useState<Live | null>(null);
  const [starting, setStarting] = React.useState(false);
  const [notice, setNotice] = React.useState<Notice | null>(null);

  function finish(next: Notice | null) {
    active.current = null;
    setLive(null);
    setStarting(false);
    setNotice(next);
  }

  function receive(id: number, status: Readonly<LiveStatus>) {
    if (active.current !== id) return;
    if (status.kind === "ready") {
      setLive({ id, seconds: status.seconds, asks: status.asks });
      setStarting(false);
    } else {
      finish(endNotice(status, requested.current));
    }
  }

  function begin(id: number) {
    active.current = id;
    requested.current = false;
    setStarting(true);
    setNotice(null);
  }

  function requestEnd() {
    requested.current = true;
  }

  return { active, live, starting, notice, setNotice, finish, receive, begin, requestEnd };
}

export function useSession() {
  const state = useLive();
  const { active, finish } = state;

  function start() {
    if (active.current !== null) return;
    const session = startLive((status) => {
      state.receive(session.id, status);
    });
    state.begin(session.id);
    session.started
      .then((accepted) => {
        if (!accepted && active.current === session.id) finish(null);
      })
      .catch((reason: unknown) => {
        if (active.current === session.id) finish(startFailure(reason));
      });
  }

  function end() {
    const id = active.current;
    if (id === null) return;
    state.requestEnd();
    stopLive(id).catch(() => {
      if (active.current === id) state.setNotice(endFailure);
    });
  }

  const info = useAgent();
  const { live, starting, notice } = state;
  return { agent: info, local: info?.local === true, live, starting, notice, start, end };
}

export type Session = Readonly<ReturnType<typeof useSession>>;
