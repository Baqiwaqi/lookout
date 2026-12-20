import type { AgentInfo, LiveStatus } from "../conversation/conversation.generated";

export type Notice = { readonly text: string; readonly failed: boolean };

export function countdown(seconds: number) {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

export function stepsNote(asks: boolean) {
  return asks
    ? null
    : { label: "All steps allowed", title: "Steps run without asking until the session ends." };
}

export function unconfigured(agent: Readonly<AgentInfo> | null) {
  return agent?.name === null;
}

export function consent(agent: Readonly<AgentInfo> | null) {
  if (agent === null) return "Lookout shares your screen after you confirm.";
  if (agent.name === null) return "No model is configured. Check LOOKOUT_AGENT or LOOKOUT_MODEL.";
  if (agent.local) return "Lookout sees your screen after you confirm. It stays on this PC.";
  return `Lookout shares your screen with ${agent.name} after you confirm.`;
}

export function endNotice(status: Readonly<LiveStatus>, requested: boolean): Notice | null {
  if (status.kind === "failed")
    return { text: "The session stopped because screen capture failed.", failed: true };
  return requested ? null : { text: "The session ended.", failed: false };
}

export function startFailure(reason: unknown): Notice {
  return {
    text: typeof reason === "string" ? reason : "Could not start the session.",
    failed: true,
  };
}
