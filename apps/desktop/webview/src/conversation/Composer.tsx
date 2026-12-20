import * as React from "react";
import { Microphone, usePushToTalk } from "../voice/PushToTalk";
import { composerHint } from "./composerHint";
import type { Conversation } from "./useConversation";

type Props = {
  readonly conversation: Conversation;
  readonly local: boolean;
  readonly canDictate: boolean;
  readonly notice: string;
  readonly rows: number;
};

type Key = Readonly<Pick<React.KeyboardEvent, "key" | "shiftKey" | "repeat" | "preventDefault">> & {
  readonly nativeEvent: Readonly<Pick<KeyboardEvent, "isComposing">>;
};

function useDraft(pending: boolean) {
  const field = React.useRef<HTMLTextAreaElement>(null);
  const [draft, setDraft] = React.useState("");
  const append = React.useCallback((text: string) => {
    setDraft((current) => current + (/\S$/u.test(current) ? " " : "") + text);
    field.current?.focus();
  }, []);
  const voice = usePushToTalk(append, pending);
  React.useLayoutEffect(() => {
    if (!pending) field.current?.focus();
  }, [pending]);
  return { field, draft, setDraft, voice };
}

function useEscape(action: () => void) {
  const escape = React.useEffectEvent(action);
  React.useEffect(() => {
    function keyDown(event: Readonly<Pick<KeyboardEvent, "key">>) {
      if (event.key === "Escape") escape();
    }
    window.addEventListener("keydown", keyDown);
    return () => {
      window.removeEventListener("keydown", keyDown);
    };
  }, []);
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

function Status({ error, hint }: { readonly error: string; readonly hint: string }) {
  if (error) return <p role="alert">{error}</p>;
  return <p>{hint}</p>;
}

export function Composer(props: Props) {
  const { conversation, local, canDictate } = props;
  const { request } = conversation;
  const { field, draft, setDraft, voice } = useDraft(request.pending);
  const disabled = !draft.trim() || voice.status !== "idle" || request.pending;
  useEscape(request.pending ? request.cancel : conversation.dismiss);

  function send() {
    if (disabled) return;
    voice.clearError();
    conversation.send(draft, () => {
      setDraft("");
    });
  }

  function keyDown(event: Key) {
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (!event.repeat) send();
  }

  const hint = composerHint({ ...request, voice: voice.status, canDictate });
  return (
    <div className="composer">
      <Status error={voice.error || request.error || props.notice} hint={hint} />
      <textarea
        ref={field}
        aria-label="Message"
        placeholder={local ? "Find a button or label…" : "Ask or tell Lookout what to do…"}
        rows={props.rows}
        value={draft}
        readOnly={request.pending}
        onChange={() => {
          voice.clearError();
          request.setError("");
          setDraft(field.current?.value ?? "");
        }}
        onKeyDown={keyDown}
      />
      <Microphone voice={voice} />
      {request.pending ? (
        <StopButton cancel={request.cancel} />
      ) : (
        <SendButton disabled={disabled} send={send} />
      )}
    </div>
  );
}
