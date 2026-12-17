import * as React from "react";
import { Conversation } from "./conversation/Conversation";
import { closeWindow } from "./window.ipc";
import "./lookout.css";

export function Lookout() {
  const [error, setError] = React.useState("");

  function close() {
    closeWindow().catch(() => {
      setError("Could not close the window.");
    });
  }

  return (
    <main>
      <header data-tauri-drag-region="">
        <div className="brand">
          <img src="/lookout.svg" alt="" width="34" height="27" />
          Lookout
        </div>
        {error && <span role="alert">{error}</span>}
        <button type="button" aria-label="Close" title="Close" onClick={close}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="m6 6 12 12M6 18 18 6" />
          </svg>
        </button>
      </header>
      <Conversation />
    </main>
  );
}
