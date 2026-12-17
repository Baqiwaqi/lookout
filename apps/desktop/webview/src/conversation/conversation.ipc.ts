import { Channel, invoke } from "@tauri-apps/api/core";
import type { AskOutcome, AskRequest } from "./conversation.generated";

export function ask(
  request: Readonly<AskRequest>,
  screen: boolean,
  receive: (result: Readonly<AskOutcome>) => void,
) {
  const outcome = new Channel<AskOutcome>(receive);
  const started = invoke<void>(screen ? "ask_with_screen" : "ask", { request, outcome });
  started.catch(() => {
    receive({ kind: "error", code: "request_failed" });
  });
  return () => started.then(() => invoke<void>("stop", { id: outcome.id }));
}

export function agentName() {
  return invoke<string>("agent_name");
}

export function dismissOverlay() {
  void invoke<void>("dismiss_overlay").catch(() => null);
}
