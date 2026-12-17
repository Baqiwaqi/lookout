import * as React from "react";
import { Conversation } from "./conversation/Conversation";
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
      <p>No conversations yet</p>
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

function WindowHeader({ expanded }: { readonly expanded: boolean }) {
  const [error, setError] = React.useState("");
  const sizeLabel = expanded ? "Collapse" : "Expand";

  function resize() {
    setError("");
    resizeWindow(!expanded).catch(() => {
      setError("Could not resize the window.");
    });
  }

  function close() {
    closeWindow().catch(() => {
      setError("Could not close the window.");
    });
  }

  return (
    <header data-tauri-drag-region="">
      <div className="brand">
        <img src="/lookout.svg" alt="" width="34" height="27" />
        Lookout
      </div>
      {error && <span role="alert">{error}</span>}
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

export function Lookout() {
  const library = useSpeechModels();
  const [settings, showSettings] = React.useState(false);
  const expanded = React.useSyncExternalStore(watchPanel, () => panel.matches);

  return (
    <main className={expanded ? "expanded" : "compact"}>
      <WindowHeader expanded={expanded} />
      {expanded && (
        <Sidebar
          open={settings}
          toggle={() => {
            showSettings(!settings);
          }}
        />
      )}
      <section aria-label="Conversation">
        {expanded &&
          (settings ? (
            <SpeechModels
              library={library}
              close={() => {
                showSettings(false);
              }}
            />
          ) : (
            <div className="welcome">
              <img src="/lookout.svg" alt="" width="54" height="42" />
              <h1>What can I help with?</h1>
              <p>
                {Boolean(library.settings?.selected) || library.settings?.external === true
                  ? "Hold F8 to dictate · Draft only"
                  : "Choose a speech model in Settings to use F8."}
              </p>
            </div>
          ))}
        <Conversation expanded={expanded} />
      </section>
    </main>
  );
}
