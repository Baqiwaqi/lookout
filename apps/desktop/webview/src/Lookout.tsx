import * as React from "react";
import { Reply, useReview, type Review } from "./conversation/Reply";
import { Conversation, type Answer, type Ending } from "./conversation/Conversation";
import { LiveScreen, useLiveScreen, type Live } from "./conversation/LiveScreen";
import { agentName, dismissOverlay } from "./conversation/conversation.ipc";
import { closeWindow, resizeWindow } from "./window.ipc";
import "./lookout.css";
import { SpeechModels } from "./settings/SpeechModels";
import { useSpeechModels } from "./settings/useSpeechModels";

const panel = window.matchMedia("(min-height: 360px)");

function watchPanel(notify: () => void) {
  panel.addEventListener("change", notify);
  return () => {
    panel.removeEventListener("change", notify);
  };
}

function Sidebar({ open, toggle }: { readonly open: boolean; readonly toggle: () => void }) {
  return (
    <aside>
      <button type="button" disabled>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 4v16M4 12h16" />
        </svg>
        New chat
      </button>
      <h2>Conversations</h2>
      <p>Current chat</p>
      <button type="button" aria-pressed={open} onClick={toggle}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="m10 2-.8 2.6-2 .9-2.6-.7-2 3.5 1.9 1.9v3.6l-1.9 1.9 2 3.5 2.6-.7 2 .9L10 22h4l.8-2.6 2-.9 2.6.7 2-3.5-1.9-1.9v-3.6l1.9-1.9-2-3.5-2.6.7-2-.9L14 2z" />
          <circle cx="12" cy="12" r="3.5" />
        </svg>
        Settings
      </button>
    </aside>
  );
}

function useWindowControls(expanded: boolean, compactHeight: number) {
  const [error, setError] = React.useState("");

  const previous = React.useRef(compactHeight);
  React.useEffect(() => {
    const changed = previous.current !== compactHeight;
    previous.current = compactHeight;
    if (changed && !panel.matches) {
      resizeWindow(false, compactHeight).catch(() => {
        setError("Expand to see the answer.");
      });
    }
  }, [compactHeight]);

  function resize() {
    setError("");
    resizeWindow(!expanded, compactHeight).catch(() => {
      setError("Could not resize the window.");
    });
  }

  function close() {
    closeWindow().catch(() => {
      setError("Could not close the window.");
    });
  }

  return { error, resize, close };
}

function useMode(clear: () => void, invalidateClick: () => void) {
  const [local, setLocal] = React.useState(false);
  const [pending, setPending] = React.useState(false);
  const live: Live = useLiveScreen(local, invalidateClick);
  function begin(value: boolean) {
    if (value) invalidateClick();
    setPending(value);
  }
  function select(next: boolean) {
    if (local === next || pending || live.busy) return;
    if (live.ready) live.stop();
    dismissOverlay();
    clear();
    setLocal(next);
  }
  return { local, pending, setPending: begin, live, select };
}

type Mode = Readonly<ReturnType<typeof useMode>>;

function ModeSwitch({ mode }: { readonly mode: Mode }) {
  const [name, setName] = React.useState("Agent");
  React.useEffect(() => {
    agentName()
      .then(setName)
      .catch(() => {
        setName("Unknown agent");
      });
  }, []);
  const disabled = mode.pending || mode.live.busy;
  return (
    <fieldset className="modes" aria-label="Assistant mode">
      <button
        type="button"
        aria-pressed={mode.local}
        disabled={disabled}
        title="Find a target on this PC"
        onClick={() => {
          mode.select(true);
        }}
      >
        Local
      </button>
      <button
        type="button"
        aria-pressed={!mode.local}
        disabled={disabled}
        title={name}
        onClick={() => {
          mode.select(false);
        }}
      >
        {name.split(" · ")[0] ?? "Agent"}
      </button>
    </fieldset>
  );
}

function WindowHeader({
  expanded,
  compactHeight,
  mode,
}: {
  readonly mode: Mode;
  readonly expanded: boolean;
  readonly compactHeight: number;
}) {
  const { error, resize, close } = useWindowControls(expanded, compactHeight);
  const sizeLabel = expanded ? "Collapse" : "Expand";

  return (
    <header data-tauri-drag-region="">
      <div className="brand">
        <img src="/lookout.svg" alt="" width="34" height="27" />
        <span>Lookout</span>
      </div>
      {error && <span role="alert">{error}</span>}
      <ModeSwitch mode={mode} />
      <LiveScreen live={mode.live} />
      <button type="button" aria-label={sizeLabel} title={sizeLabel} onClick={resize}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d={
              expanded
                ? "M21 3l-7 7m0-6v6h6M3 21l7-7m0 6v-6H4"
                : "M14 10l7-7m-6 0h6v6M10 14l-7 7m6 0H3v-6"
            }
          />
        </svg>
      </button>
      <button type="button" aria-label="Close" title="Close" onClick={close}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="m6 6 12 12M6 18 18 6" />
        </svg>
      </button>
    </header>
  );
}

function Welcome({ canDictate, mode }: { readonly canDictate: boolean; readonly mode: Mode }) {
  if (mode.local)
    return (
      <div className="welcome">
        <h1>What should I point to?</h1>
        <p>Try “Search” or “Show me the Save button”. The image stays on this PC.</p>
      </div>
    );
  const live = mode.live.ready !== undefined;
  return (
    <div className="welcome">
      <img src="/lookout.svg" alt="" width="54" height="42" />
      <h1>What can I help with?</h1>
      <p>
        {canDictate
          ? live
            ? "Hold F8 to dictate · Enter uses Live screen"
            : "Hold F8 to dictate · Enter sends text only"
          : "Choose a speech model in Settings to use F8."}
      </p>
    </div>
  );
}

function awaitingReview(answer: Answer | null, review: Review) {
  if (answer === null || answer.ending !== null || answer.clickId === null) return false;
  return review.waiting(answer.clickId);
}

function useReplies() {
  const [preview, setPreview] = React.useState("");
  const [answer, setAnswer] = React.useState<Answer | null>(null);
  const review = useReview(answer?.clickId ?? null);
  function onAnswer(next: Answer) {
    setAnswer(next);
    if (next.clickId !== null && next.proposal !== null && document.hasFocus()) {
      review.start(next.clickId, next.proposal);
    }
  }
  function onEnded(ending: Ending, completed: number) {
    if (ending === "stopped") dismissOverlay();
    setAnswer(
      (current) =>
        current &&
        (current.ending === null
          ? { ...current, clickId: null, proposal: null, completed, ending }
          : current),
    );
  }
  function onDelta(delta: string | null) {
    setPreview((current) => (delta === null ? "" : current + delta));
  }
  function invalidateClick() {
    setAnswer((current) => current && { ...current, clickId: null, proposal: null });
  }
  function dismiss() {
    dismissOverlay();
    setAnswer((current) => current && { ...current, marker: null, clickId: null, proposal: null });
  }
  const reviewing = awaitingReview(answer, review);
  const hasMarker = Boolean(answer?.marker);
  const compactHeight = hasMarker ? 348 : answer || preview ? 250 : 120;
  function clear() {
    setAnswer(null);
  }
  return {
    preview,
    answer,
    onDelta,
    onAnswer,
    onEnded,
    review,
    reviewing,
    dismiss,
    invalidateClick,
    compactHeight,
    clear,
  };
}

export function Lookout() {
  const replies = useReplies();
  const { preview, answer, dismiss, invalidateClick, compactHeight, clear } = replies;
  const library = useSpeechModels();
  const mode = useMode(clear, invalidateClick);

  const [settings, showSettings] = React.useState(false);
  function toggleSettings() {
    showSettings(!settings);
  }
  const expanded = React.useSyncExternalStore(watchPanel, () => panel.matches);
  const canDictate = Boolean(library.settings?.selected) || library.settings?.external === true;

  return (
    <main className={expanded ? "expanded" : "compact"}>
      <WindowHeader mode={mode} expanded={expanded} compactHeight={compactHeight} />
      {expanded && <Sidebar open={settings} toggle={toggleSettings} />}
      <section aria-label="Conversation">
        {expanded && settings ? (
          <SpeechModels library={library} close={toggleSettings} />
        ) : preview ? (
          <output className="answer" aria-live="off">
            {preview}
          </output>
        ) : answer ? (
          <Reply local={mode.local} answer={answer} dismiss={dismiss} review={replies.review} />
        ) : (
          expanded && <Welcome mode={mode} canDictate={canDictate} />
        )}
        <Conversation
          key={mode.local ? "local" : "agent"}
          local={mode.local}
          pending={mode.pending}
          setPending={mode.setPending}
          liveId={mode.live.ready?.id ?? null}
          direct={mode.live.ready?.direct ?? false}
          liveError={mode.live.error}
          expanded={expanded}
          reviewing={replies.reviewing}
          dismiss={dismiss}
          onAnswer={replies.onAnswer}
          onEnded={replies.onEnded}
          onDelta={replies.onDelta}
        />
      </section>
    </main>
  );
}
