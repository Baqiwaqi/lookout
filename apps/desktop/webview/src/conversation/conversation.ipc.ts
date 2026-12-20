import { Channel, invoke } from "@tauri-apps/api/core";
import type { AskOutcome, AskRequest, InputAction, LiveStatus } from "./conversation.generated";

export function ask(
  request: Readonly<AskRequest>,
  screen: boolean,
  local: boolean,
  liveId: number | null,
  receive: (result: Readonly<AskOutcome>) => void,
) {
  const outcome = new Channel<AskOutcome>(receive);
  const started = local
    ? invoke<void>("point_locally", { request, outcome, id: liveId })
    : screen && liveId !== null
      ? invoke<void>("ask_live", { request, outcome, id: liveId })
      : invoke<void>(screen ? "ask_with_screen" : "ask", { request, outcome });
  started.catch(() => {
    receive({ kind: "error", code: "request_failed", steps: 0 });
  });
  return () => started.then(() => invoke<void>("stop", { id: outcome.id }));
}

export function agentName() {
  return invoke<string>("agent_name");
}

export function dismissOverlay() {
  void invoke<void>("dismiss_overlay").catch(() => null);
}

export function startLive(local: boolean, receive: (value: Readonly<LiveStatus>) => void) {
  const status = new Channel<LiveStatus>(receive);
  return { id: status.id, started: invoke<boolean>("start_live", { local, status }) };
}

export function stopLive(id: number) {
  return invoke<void>("stop_live", { id });
}

export function reviewInput(id: string, action: InputAction) {
  return invoke<boolean>("review_input", { id, action });
}
