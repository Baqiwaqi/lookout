import { Channel, invoke } from "@tauri-apps/api/core";
import type { AskOutcome, AskRequest, InputAction } from "./conversation.generated";

export function ask(
  request: Readonly<AskRequest>,
  session: number,
  receive: (result: Readonly<AskOutcome>) => void,
) {
  const outcome = new Channel<AskOutcome>(receive);
  const started = invoke<void>("ask_live", { request, outcome, id: session });
  started.catch(() => {
    receive({ kind: "error", code: "request_failed", steps: 0 });
  });
  return () => started.then(() => invoke<void>("stop", { id: outcome.id }));
}

export function dismissOverlay() {
  void invoke<void>("dismiss_overlay").catch(() => null);
}

export function reviewInput(id: string, action: InputAction) {
  return invoke<boolean>("review_input", { id, action });
}
