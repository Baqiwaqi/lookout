export type DictationOutcome = { "kind": "transcript", text: string, } | { "kind": "failed", message: string, } | { "kind": "cancelled" };
