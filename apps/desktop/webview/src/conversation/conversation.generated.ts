export type AskRequest = { question: string, };

export type AskOutcome = { "kind": "delta", text: string, } | { "kind": "answer", text: string, used_screen: boolean, marker: string | null, } | { "kind": "cancelled" } | { "kind": "error", code: AskErrorCode, };

export type AskErrorCode = "empty_question" | "busy" | "model_not_configured" | "codex_failed" | "capture_failed" | "request_failed";
