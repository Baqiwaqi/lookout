import * as React from "react";
import { Microphone, usePushToTalk } from "../voice/PushToTalk";
import { ask, dismissOverlay } from "./conversation.ipc";
import { routeQuestion, type LiveSession } from "./routing";
import type { AskErrorCode, AssistantMode } from "./conversation.generated";

const errors: Record<AskErrorCode, string> = {
  empty_question: "Enter a question.",
  busy: "Wait for the current answer.",
  model_not_configured: "Set LOOKOUT_AGENT=codex or LOOKOUT_MODEL.",
  codex_failed: "Check Codex and run codex login if needed.",
  local_failed: "Local vision failed. Try the exact label or check the local model.",
  live_unavailable: "Live screen is unavailable. Try sharing again.",
  capture_failed: "Capture failed. Check gnome-screenshot.",
  request_failed: "Lookout could not get a valid reply.",
};

export type Answer = {
  readonly question: string;
  readonly text: string;
  readonly provider: string;
  readonly marker: string | null;
};

type Props = {
  readonly mode: AssistantMode;
  readonly agent: string;
  readonly pending: boolean;
  readonly setPending: (pending: boolean) => void;
  readonly session: LiveSession | undefined;
  readonly liveError: string;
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

function useQuestion({ onAnswer, onDelta, mode, agent, session, pending, setPending }: Props) {
  const active = React.useRef<ReturnType<typeof ask> | null>(null);
  const field = useDraft(pending);
  const { draft, voice, setDraft, setError } = field;
  const { local, liveId } = routeQuestion(mode, draft, session);
  const disabled = !draft.trim() || voice.status !== "idle" || pending;

  function send(screen: boolean) {
    if (disabled || active.current) return;
    setError("");
    voice.clearError();
    setPending(true);
    const stop = ask({ question: draft }, screen, local, liveId, (result) => {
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
          provider: local
            ? "Local"
            : agent + (result.used_screen ? " · Screen shared" : " · Text only"),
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

  return { ...field, local, live: liveId !== null, pending, disabled, send, cancel };
}

type Question = Readonly<
  Pick<ReturnType<typeof useQuestion>, "local" | "pending" | "disabled" | "send" | "cancel">
> & { readonly voice: Readonly<ReturnType<typeof usePushToTalk>> };

function StopButton({ cancel }: { readonly cancel: () => void }) {
  return (
    <button type="button" className="send" aria-label="Stop" title="Stop" onClick={cancel}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" />
      </svg>
    </button>
  );
}

function Controls({ turn, live }: { readonly turn: Question; readonly live: boolean }) {
  if (turn.pending) return <StopButton cancel={turn.cancel} />;
  return (
    <>
      {!turn.local && (
        <button
          type="button"
          disabled={turn.disabled}
          aria-label={live ? "Send text only" : "Ask with screen"}
          title={live ? "Send text only · Ctrl+Enter" : "Ask with screen · Confirm before sharing"}
          onClick={() => {
            turn.send(!live);
          }}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            {live ? (
              <path d="M5 8h14M5 12h10M5 16h7" />
            ) : (
              <>
                <rect x="2" y="4" width="20" height="14" rx="2" />
                <path d="M12 18v3m-4 0h8" />
              </>
            )}
          </svg>
        </button>
      )}
      <Microphone voice={turn.voice} />
      <button
        className="send"
        type="button"
        disabled={turn.disabled}
        aria-label={turn.local ? "Find locally" : "Send"}
        title={turn.local ? "Find locally" : live ? "Ask with Live screen" : "Send text only"}
        onClick={() => {
          turn.send(live);
        }}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 20V4m-7 7 7-7 7 7" />
        </svg>
      </button>
    </>
  );
}

type Key = Readonly<
  Pick<React.KeyboardEvent, "key" | "ctrlKey" | "shiftKey" | "repeat" | "preventDefault">
> & {
  readonly nativeEvent: Readonly<Pick<KeyboardEvent, "isComposing">>;
};

function useEscape(action: () => void) {
  const escapeAction = React.useEffectEvent(action);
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
}

function screenHint(
  props: Props,
  turn: Readonly<Pick<ReturnType<typeof useQuestion>, "local" | "live" | "draft">>,
) {
  if (props.mode === "auto" && !turn.draft.trim())
    return `Local for pointing · ${props.agent} for questions`;
  if (turn.local) return turn.live ? "Local · Enter to point" : "Local · Confirm on Enter";
  if (!turn.live) return `${props.agent} · Text only`;
  return props.session?.delivery === "with_question"
    ? `${props.agent} · Share on Enter · Ctrl+Enter text only`
    : `${props.agent} · Screen on request · Ctrl+Enter text only`;
}

export function Conversation(props: Props) {
  const turn = useQuestion(props);
  const { question, pending, live } = turn;
  const error = turn.error || props.liveError;
  useEscape(pending ? turn.cancel : dismissOverlay);
  React.useLayoutEffect(() => {
    if (!pending) question.current?.focus();
  }, [pending, question]);
  const sessionId = props.session?.id;
  const previous = React.useRef(props.mode);
  React.useLayoutEffect(() => {
    if (sessionId !== undefined || previous.current !== props.mode) question.current?.focus();
    previous.current = props.mode;
  }, [sessionId, question, props.mode]);

  function keyDown(event: Key) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (turn.local && event.ctrlKey) return;
      if (!event.repeat) turn.send(live && !event.ctrlKey);
    }
  }

  return (
    <div className="composer">
      <div className="draft">
        {error && <p role="alert">{error}</p>}
        <output>
          {pending &&
            (turn.local ? "Finding locally… Esc to stop" : `Asking ${props.agent}… Esc to stop`)}
          {!pending && !error && turn.voice.status === "idle" && screenHint(props, turn)}
          {turn.voice.status === "listening" && "Listening… Release to transcribe · Esc to cancel"}
          {turn.voice.status === "transcribing" && "Transcribing… Esc to cancel"}
        </output>
        <textarea
          ref={question}
          aria-label="Question"
          placeholder={props.mode === "local" ? "Find a button or label…" : "Ask Lookout…"}
          rows={props.expanded ? 3 : 1}
          value={turn.draft}
          readOnly={pending}
          onChange={turn.edit}
          onKeyDown={keyDown}
        />
      </div>
      <Controls turn={turn} live={live} />
    </div>
  );
}
