import * as React from "react";
import { Microphone, usePushToTalk } from "../voice/PushToTalk";
import { ask, dismissOverlay } from "./conversation.ipc";
import type { AskErrorCode } from "./conversation.generated";

const errors: Record<AskErrorCode, string> = {
  empty_question: "Enter a question.",
  busy: "Wait for the current answer.",
  model_not_configured: "Set LOOKOUT_AGENT=codex or LOOKOUT_MODEL.",
  codex_failed: "Check Codex and run codex login if needed.",
  capture_failed: "Capture failed. Check gnome-screenshot.",
  request_failed: "Lookout could not get a valid reply.",
};

export type Answer = {
  readonly question: string;
  readonly text: string;
  readonly usedScreen: boolean;
  readonly marker: string | null;
};

type Props = {
  readonly expanded: boolean;
  readonly onDelta: (delta: string | null) => void;
  readonly onAnswer: (answer: Answer) => void;
};

function useDraft(pending: boolean) {
  const question = React.useRef<HTMLTextAreaElement>(null);
  const [draft, setDraft] = React.useState("");
  const [error, setError] = React.useState("");
  const append = React.useCallback((text: string) => {
    setDraft((current) => current + (/\S$/u.test(current) ? " " : "") + text);
    setError("");
    question.current?.focus();
  }, []);
  const voice = usePushToTalk(append, pending);

  function edit() {
    voice.clearError();
    setError("");
    setDraft(question.current?.value ?? "");
  }

  return { question, draft, setDraft, voice, edit, error: voice.error || error, setError };
}

function useQuestion({ onAnswer, onDelta }: Props) {
  const active = React.useRef<ReturnType<typeof ask> | null>(null);
  const [pending, setPending] = React.useState(false);
  const field = useDraft(pending);
  const { draft, voice, setDraft, setError } = field;
  const disabled = !draft.trim() || voice.status !== "idle" || pending;

  function send(screen: boolean) {
    if (disabled || active.current) return;
    setError("");
    voice.clearError();
    setPending(true);
    const stop = ask({ question: draft }, screen, (result) => {
      if (active.current !== stop) return;
      if (result.kind === "delta") {
        onDelta(result.text);
        return;
      }
      onDelta(null);
      active.current = null;
      setPending(false);
      if (result.kind === "error") setError(errors[result.code]);
      if (result.kind === "answer") {
        setDraft("");
        onAnswer({
          question: draft,
          text: result.text,
          usedScreen: result.used_screen,
          marker: result.marker,
        });
      }
    });
    active.current = stop;
  }

  function cancel() {
    active.current?.().catch(() => {
      setError("Could not stop the request.");
    });
  }

  return { ...field, pending, disabled, send, cancel };
}

type Question = Readonly<
  Pick<ReturnType<typeof useQuestion>, "pending" | "disabled" | "send" | "cancel">
> & { readonly voice: Readonly<ReturnType<typeof usePushToTalk>> };

function Controls({ turn }: { readonly turn: Question }) {
  if (turn.pending)
    return (
      <button type="button" className="send" aria-label="Stop" title="Stop" onClick={turn.cancel}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" />
        </svg>
      </button>
    );
  return (
    <>
      <button
        type="button"
        disabled={turn.disabled}
        aria-label="Ask with screen"
        title="Ask with screen · Confirm before sharing"
        onClick={() => {
          turn.send(true);
        }}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <rect x="2" y="4" width="20" height="14" rx="2" />
          <path d="M12 18v3m-4 0h8" />
        </svg>
      </button>
      <Microphone voice={turn.voice} />
      <button
        className="send"
        type="button"
        disabled={turn.disabled}
        aria-label="Send"
        title="Send text only"
        onClick={() => {
          turn.send(false);
        }}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 20V4m-7 7 7-7 7 7" />
        </svg>
      </button>
    </>
  );
}

type Key = Readonly<Pick<React.KeyboardEvent, "key" | "shiftKey" | "repeat" | "preventDefault">> & {
  readonly nativeEvent: Readonly<Pick<KeyboardEvent, "isComposing">>;
};

export function Conversation(props: Props) {
  const turn = useQuestion(props);
  const { question, pending } = turn;
  const escapeAction = React.useEffectEvent(pending ? turn.cancel : dismissOverlay);
  React.useEffect(() => {
    function escape(event: Readonly<Pick<KeyboardEvent, "key">>) {
      if (event.key !== "Escape") return;
      escapeAction();
    }
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("keydown", escape);
    };
  }, []);

  React.useLayoutEffect(() => {
    if (!pending) question.current?.focus();
  }, [pending, question]);

  function keyDown(event: Key) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (!event.repeat) turn.send(false);
    }
  }

  return (
    <div className="composer">
      <div className="draft">
        {turn.error && <p role="alert">{turn.error}</p>}
        <output>
          {pending && "Asking… Esc to stop"}
          {turn.voice.status === "listening" && "Listening… Release to transcribe · Esc to cancel"}
          {turn.voice.status === "transcribing" && "Transcribing… Esc to cancel"}
        </output>
        <textarea
          ref={question}
          aria-label="Question"
          placeholder="Ask Lookout…"
          rows={props.expanded ? 3 : 1}
          value={turn.draft}
          readOnly={pending}
          onChange={turn.edit}
          onKeyDown={keyDown}
        />
      </div>
      <Controls turn={turn} />
    </div>
  );
}
