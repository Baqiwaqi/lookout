import * as React from "react";

export function Conversation() {
  const question = React.useRef<HTMLTextAreaElement>(null);

  React.useEffect(() => {
    question.current?.focus();
  }, []);

  return (
    <div className="composer">
      <textarea ref={question} aria-label="Question" rows={1} placeholder="Ask Lookout…" />
      <button className="send" type="button" disabled aria-label="Send" title="No model connected">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 20V4m-7 7 7-7 7 7" />
        </svg>
      </button>
    </div>
  );
}
