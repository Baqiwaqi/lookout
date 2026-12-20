import { Channel, invoke } from "@tauri-apps/api/core";
import type { AgentInfo, LiveStatus } from "../conversation/conversation.generated";

export function agent() {
  return invoke<AgentInfo>("agent");
}

export function startLive(receive: (value: Readonly<LiveStatus>) => void) {
  const status = new Channel<LiveStatus>(receive);
  return { id: status.id, started: invoke<boolean>("start_live", { status }) };
}

export function stopLive(id: number) {
  return invoke<void>("stop_live", { id });
}
