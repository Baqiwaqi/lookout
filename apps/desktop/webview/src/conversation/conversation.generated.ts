export type AskRequest = { question: string, };

export type AskOutcome = { "kind": "answer", text: string, } | { "kind": "error", code: AskErrorCode, };

export type AskErrorCode = "empty_question" | "busy" | "model_not_configured" | "request_failed";
