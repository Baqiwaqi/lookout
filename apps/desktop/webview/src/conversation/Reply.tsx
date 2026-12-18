import * as React from "react";
import type { Answer } from "./Conversation";
import { reviewClick } from "./conversation.ipc";

function ClickAction({ id }: { readonly id: string }) {
  const [message, setMessage] = React.useState("");
  React.useEffect(() => {
    const timer = window.setTimeout(() => {
      setMessage((current) => current || "Click expired");
    }, 30_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  function review() {
    setMessage("Confirm in dialog…");
    reviewClick(id)
      .then((clicked) => {
        setMessage(clicked ? "Clicked once" : "Click cancelled");
      })
      .catch((error: unknown) => {
        setMessage(typeof error === "string" ? error : "Click unavailable. Ask again.");
      });
  }
  if (message) return <output className="click-result">{message}</output>;
  return (
    <button
      type="button"
      className="review-click"
      title="Review a single left click"
      onClick={review}
    >
      Click…
    </button>
  );
}

export function Reply({
  answer,
  dismiss,
  local,
}: {
  readonly local: boolean;
  readonly answer: Answer;
  readonly dismiss: () => void;
}) {
  return (
    <output className="answer">
      {answer.marker !== null && (
        <button type="button" className="dismiss" onClick={dismiss}>
          Hide preview
        </button>
      )}
      {answer.marker !== null && answer.clickId !== null && (
        <ClickAction key={answer.clickId} id={answer.clickId} />
      )}
      <span>
        {local ? "On this PC" : answer.usedScreen ? "Screen shared" : "Text only"} ·{" "}
        {answer.question}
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
