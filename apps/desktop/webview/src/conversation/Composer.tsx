import * as React from "react";
import { Microphone } from "../voice/Microphone";
import { composerHint } from "./composerHint";
import type { Conversation } from "./useConversation";
import { useDraft } from "./useDraft";
import { useEscape } from "./useEscape";

type Props = {
  readonly conversation: Conversation;
  readonly local: boolean;
  readonly canDictate: boolean;
  readonly notice: string;
  readonly rows: number;
};

export function Composer({ conversation, local, canDictate, notice, rows }: Props) {
  const { request } = conversation;
  const draft = useDraft(conversation);
  useEscape(request.pending ? request.cancel : conversation.dismiss);
  const hint = composerHint({ ...request, voice: draft.voice.status, canDictate });
  return (
    <div className="composer">
      <Status error={draft.voice.error || request.error || notice} hint={hint} />
      <textarea
        ref={draft.field}
        aria-label="Message"
        placeholder={local ? "Find a button or label…" : "Ask or tell Lookout what to do…"}
        rows={rows}
        value={draft.text}
        readOnly={request.pending}
        onChange={draft.change}
        onKeyDown={draft.keyDown}
      />
      <Microphone voice={draft.voice} />
      {request.pending ? (
        <StopButton cancel={request.cancel} />
      ) : (
        <SendButton disabled={draft.disabled} send={draft.send} />
      )}
    </div>
  );
}

function Status({ error, hint }: { readonly error: string; readonly hint: string }) {
  if (error) return <p role="alert">{error}</p>;
  return <p>{hint}</p>;
}

function SendButton({ disabled, send }: { readonly disabled: boolean; readonly send: () => void }) {
  return (
    <button
      type="button"
      className="send"
      disabled={disabled}
      aria-label="Send"
      title="Send"
      onClick={send}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M12 20V4m-7 7 7-7 7 7" />
      </svg>
    </button>
  );
}

function StopButton({ cancel }: { readonly cancel: () => void }) {
  return (
    <button type="button" className="send" aria-label="Stop" title="Stop · Esc" onClick={cancel}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor" />
      </svg>
    </button>
  );
}
