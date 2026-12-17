import * as React from "react";
import { Conversation, type Answer } from "./conversation/Conversation";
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

function AgentName() {
  const [name, setName] = React.useState("");
  React.useEffect(() => {
    agentName()
      .then(setName)
      .catch(() => {
        setName("Unknown agent");
      });
  }, []);
  return <span className="agent">{name}</span>;
}

function WindowHeader({
  expanded,
  compactHeight,
  live,
}: {
  readonly live: Live;
  readonly expanded: boolean;
  readonly compactHeight: number;
}) {
  const { error, resize, close } = useWindowControls(expanded, compactHeight);
  const sizeLabel = expanded ? "Collapse" : "Expand";

  return (
    <header data-tauri-drag-region="">
      <div className="brand">
        <img src="/lookout.svg" alt="" width="34" height="27" />
        Lookout
        <AgentName />
      </div>
      {error && <span role="alert">{error}</span>}
      <LiveScreen live={live} />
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

function Welcome({ canDictate, live }: { readonly canDictate: boolean; readonly live: boolean }) {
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

function Reply({ answer, dismiss }: { readonly answer: Answer; readonly dismiss: () => void }) {
  return (
    <output className="answer">
      {answer.marker !== null && (
        <button type="button" className="dismiss" onClick={dismiss}>
          Hide preview
        </button>
      )}
      <span>
        {answer.usedScreen ? "Screen shared" : "Text only"} · {answer.question}
      </span>
      {answer.marker !== null && (
        <img
          className="marker"
          src={`data:image/png;base64,${answer.marker}`}
          alt="The red ring marks the suggested location on the shared screenshot."
          draggable={false}
        />
      )}
      {answer.text}
    </output>
  );
}

function useReplies() {
  const [preview, setPreview] = React.useState("");
  const [answer, setAnswer] = React.useState<Answer>();
  function onDelta(delta: string | null) {
    setPreview((current) => (delta === null ? "" : current + delta));
  }
  function dismiss() {
    dismissOverlay();
    setAnswer((current) => current && { ...current, marker: null });
  }
  const hasMarker = Boolean(answer?.marker);
  const compactHeight = hasMarker ? 348 : answer || preview ? 250 : 120;
  return { preview, answer, onDelta, onAnswer: setAnswer, dismiss, compactHeight };
}

export function Lookout() {
  const { preview, answer, onDelta, onAnswer, dismiss, compactHeight } = useReplies();
  const library = useSpeechModels();
  const live = useLiveScreen();
  const [settings, showSettings] = React.useState(false);
  const expanded = React.useSyncExternalStore(watchPanel, () => panel.matches);
  const canDictate = Boolean(library.settings?.selected) || library.settings?.external === true;

  return (
    <main className={expanded ? "expanded" : "compact"}>
      <WindowHeader live={live} expanded={expanded} compactHeight={compactHeight} />
      {expanded && (
        <Sidebar
          open={settings}
          toggle={() => {
            showSettings(!settings);
          }}
        />
      )}
      <section aria-label="Conversation">
        {expanded && settings ? (
          <SpeechModels
            library={library}
            close={() => {
              showSettings(false);
            }}
          />
        ) : preview ? (
          <output className="answer" aria-live="off">
            {preview}
          </output>
        ) : answer ? (
          <Reply answer={answer} dismiss={dismiss} key={answer.question + answer.text} />
        ) : (
          expanded && <Welcome live={live.ready !== undefined} canDictate={canDictate} />
        )}
        <Conversation
          liveId={live.ready?.id ?? null}
          direct={live.ready?.direct ?? false}
          liveError={live.error}
          expanded={expanded}
          onAnswer={onAnswer}
          onDelta={onDelta}
        />
      </section>
    </main>
  );
}
