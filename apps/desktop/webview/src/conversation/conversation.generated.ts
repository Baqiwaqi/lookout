export type AskRequest = { question: string, };

export type AskOutcome = { "kind": "delta", text: string, } | { "kind": "answer", text: string, used_screen: boolean, marker: string | null, click_id: string | null, proposal: InputAction | null, } | { "kind": "cancelled" } | { "kind": "error", code: AskErrorCode, };

export type AskErrorCode = "empty_question" | "busy" | "model_not_configured" | "codex_failed" | "capture_failed" | "live_unavailable" | "local_failed" | "request_failed";

export type LiveStatus = { "kind": "ready", seconds: number, direct: boolean, } | { "kind": "ended" } | { "kind": "failed" };

export type InputAction = "click" | "type" | "enter";
