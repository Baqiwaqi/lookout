import * as React from "react";

export function Conversation({ expanded }: { readonly expanded: boolean }) {
  const question = React.useRef<HTMLTextAreaElement>(null);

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
          <p>Draft only · No model connected</p>
        </div>
      )}
      <div className="composer">
        <textarea ref={question} aria-label="Question" placeholder="Ask Lookout…" />
        <button
          className="send"
          type="button"
          disabled
          aria-label="Send"
          title="No model connected"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 20V4m-7 7 7-7 7 7" />
          </svg>
        </button>
      </div>
    </section>
  );
}
