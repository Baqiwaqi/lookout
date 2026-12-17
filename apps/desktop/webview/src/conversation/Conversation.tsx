import * as React from "react";
import { Microphone, usePushToTalk } from "../voice/PushToTalk";

export function Conversation({ expanded }: { readonly expanded: boolean }) {
  const question = React.useRef<HTMLTextAreaElement>(null);

  const append = React.useCallback((text: string) => {
    const field = question.current;
    if (!field) return;
    const separator = /\S$/u.test(field.value) ? " " : "";
    field.setRangeText(separator + text, field.value.length, field.value.length, "end");
    field.focus();
  }, []);
  const voice = usePushToTalk(append);

  React.useLayoutEffect(() => {
    const field = question.current;
    if (field) {
      field.rows = expanded ? 3 : 1;
      field.focus();
    }
  }, [expanded]);

  return (
    <section aria-label="Conversation">
      {expanded && (
        <div className="welcome">
          <img src="/lookout.svg" alt="" width="54" height="42" />
          <h1>What can I help with?</h1>
          <p>Hold F8 to dictate · Draft only</p>
        </div>
      )}
      <div className="composer">
        <div className="draft">
          {voice.error && <p role="alert">{voice.error}</p>}
          <output>
            {voice.status === "listening" && "Listening… Release to transcribe · Esc to cancel"}
            {voice.status === "transcribing" && "Transcribing… Esc to cancel"}
          </output>
          <textarea
            ref={question}
            aria-label="Question"
            placeholder="Ask Lookout…"
            onInput={voice.clearError}
          />
        </div>
        <Microphone voice={voice} />
        <SendButton />
      </div>
    </section>
  );
}

function SendButton() {
  return (
    <button className="send" type="button" disabled aria-label="Send" title="No model connected">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M12 20V4m-7 7 7-7 7 7" />
      </svg>
    </button>
  );
}
