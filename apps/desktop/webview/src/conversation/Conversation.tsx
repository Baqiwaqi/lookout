import * as React from "react";
import { Microphone, usePushToTalk } from "../voice/PushToTalk";
import { ask } from "./conversation.ipc";
import type { AskErrorCode, AskOutcome, InputAction, TaskEnding } from "./conversation.generated";

const errors: Record<AskErrorCode, string> = {
  empty_question: "Enter a question.",
  busy: "Wait for the current answer.",
  model_not_configured: "Set LOOKOUT_AGENT=codex or LOOKOUT_MODEL.",
  codex_failed: "Codex could not return a valid reply. Try again or check your login.",
  local_failed: "Local vision failed. Try the exact label or check the local model.",
  live_unavailable: "Live screen is unavailable. Try sharing again.",
  capture_failed: "Capture failed. Check gnome-screenshot.",
  request_failed: "Lookout could not get a valid reply.",
};

export type Ending = TaskEnding | "stopped";

export type TaskStep = {
  readonly number: number;
  readonly text: string;
  readonly clickId: string | null;
};

export type Answer = {
  readonly question: string;
  readonly text: string;
  readonly usedScreen: boolean;
  readonly marker: string | null;
  readonly clickId: string | null;
  readonly proposal: InputAction | null;
  readonly steps: readonly TaskStep[];
  readonly completed: number;
  readonly ending: Ending | null;
};

type Props = {
  readonly local: boolean;
  readonly pending: boolean;
  readonly setPending: (pending: boolean) => void;
  readonly direct: boolean;
  readonly liveId: number | null;
  readonly liveError: string;
  readonly expanded: boolean;
  readonly reviewing: boolean;
  readonly onDelta: (delta: string | null) => void;
  readonly dismiss: () => void;
  readonly onAnswer: (answer: Answer) => void;
  readonly onEnded: (ending: Ending, completed: number) => void;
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

type Task = Readonly<Pick<Props, "onAnswer" | "onEnded">> & {
  readonly question: string;
  readonly setPhase: (step: number | null) => void;
};

function follow({ question, onAnswer, onEnded, setPhase }: Task) {
  let steps: readonly TaskStep[] = [];
  return (result: Readonly<AskOutcome>) => {
    if (result.kind === "working") setPhase(result.step);
    if (result.kind === "step") {
      steps = [...steps, { number: result.number, text: result.text, clickId: result.click_id }];
      setPhase(result.number);
      onAnswer({
        question,
        text: "",
        usedScreen: true,
        marker: result.marker,
        clickId: result.click_id,
        proposal: result.proposal,
        steps,
        completed: 0,
        ending: null,
      });
    }
    if (result.kind === "working" || result.kind === "step") return true;
    setPhase(null);
    if (result.kind !== "answer") {
      if (steps.length > 0) onEnded("stopped", result.kind === "delta" ? 0 : result.steps);
    } else if (result.ending === "answered" || result.ending === "stuck") {
      onAnswer({
        question,
        text: result.text,
        usedScreen: result.used_screen,
        marker: result.marker,
        clickId: result.click_id,
        proposal: null,
        steps,
        completed: result.steps,
        ending: result.ending,
      });
    } else {
      onEnded(result.ending, result.steps);
    }
    return false;
  };
}

function useQuestion({ onAnswer, onEnded, onDelta, liveId, local, pending, setPending }: Props) {
  const active = React.useRef<ReturnType<typeof ask> | null>(null);
  const [phase, setPhase] = React.useState<number | null>(null);
  const field = useDraft(pending);
  const { draft, voice, setDraft, setError } = field;
  const disabled = !draft.trim() || voice.status !== "idle" || pending;

  function send(screen: boolean) {
    if (disabled || active.current) return;
    setError("");
    voice.clearError();
    setPending(true);
    const task = follow({ question: draft, onAnswer, onEnded, setPhase });
    const stop = ask({ question: draft }, screen, local, liveId, (result) => {
      if (active.current !== stop) return;
      if (result.kind === "delta") {
        onDelta(result.text);
        return;
      }
      onDelta(null);
      if (task(result)) return;
      active.current = null;
      setPending(false);
      if (result.kind === "error") setError(errors[result.code]);
      if (result.kind === "answer") setDraft("");
    });
    active.current = stop;
  }

  function cancel() {
    active.current?.().catch(() => {
      setError("Could not stop the request.");
    });
  }

  return { ...field, local, pending, phase, disabled, send, cancel };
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

function progress(step: number | null, local: boolean, reviewing: boolean) {
  if (step === null) return local ? "Finding locally… Esc to stop" : "Asking… Esc to stop";
  return reviewing
    ? `Step ${step} · Review it above · Esc to stop`
    : `Step ${step} of up to 25… Esc to stop`;
}

function screenHint(props: Props) {
  if (props.local)
    return props.liveId === null
      ? "Enter to confirm a local screenshot"
      : "Enter to find on this PC";
  if (props.liveId === null) return "";
  return props.direct
    ? "Enter sends screen · Ctrl+Enter text only"
    : "Enter with screen · Ctrl+Enter text only";
}

export function Conversation(props: Props) {
  const turn = useQuestion(props);
  const { question, pending } = turn;
  const error = turn.error || props.liveError;
  const live = props.liveId !== null;
  useEscape(pending ? turn.cancel : props.dismiss);
  React.useLayoutEffect(() => {
    if (!pending) question.current?.focus();
  }, [pending, question]);
  React.useLayoutEffect(() => {
    if (live) question.current?.focus();
  }, [live, question]);

  function keyDown(event: Key) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (props.local && event.ctrlKey) return;
      if (!event.repeat) turn.send(live && !event.ctrlKey);
    }
  }

  return (
    <div className="composer">
      <div className="draft">
        {error && <p role="alert">{error}</p>}
        <output>
          {pending && progress(turn.phase, props.local, props.reviewing)}
          {!pending && !error && turn.voice.status === "idle" && screenHint(props)}
          {turn.voice.status === "listening" && "Listening… Release to transcribe · Esc to cancel"}
          {turn.voice.status === "transcribing" && "Transcribing… Esc to cancel"}
        </output>
        <textarea
          ref={question}
          aria-label="Question"
          placeholder={props.local ? "Find a button or label…" : "Ask Lookout…"}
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
