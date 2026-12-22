export type AskRequest = { question: string, };

export type AskOutcome = { "kind": "working", step: number, } | { "kind": "step", number: number, text: string, marker: string | null, click_id: string | null, proposal: InputAction, } | { "kind": "answer", text: string, used_screen: boolean, marker: string | null, click_id: string | null, steps: number, ending: TaskEnding, } | { "kind": "cancelled", steps: number, } | { "kind": "error", code: AskErrorCode, steps: number, };

export type AskErrorCode = "empty_question" | "busy" | "model_not_configured" | "codex_failed" | "capture_failed" | "live_unavailable" | "local_failed" | "request_failed";

export type TaskEnding = "answered" | "stuck" | "declined" | "budget" | "failures" | "live_ended";

export type LiveStatus = { "kind": "ready", seconds: number, asks: boolean, } | { "kind": "ended" } | { "kind": "failed" };

export type InputAction = "click" | "click_moving" | "type" | "enter" | "scroll" | "open";

export type AgentInfo = { name: string | null, local: boolean, };
