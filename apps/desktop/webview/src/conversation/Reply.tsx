import * as React from "react";
import type { Answer } from "./Conversation";
import type { InputAction } from "./conversation.generated";
import { reviewInput } from "./conversation.ipc";

function InputActions({ id }: { readonly id: string }) {
  const [message, setMessage] = React.useState("");
  React.useEffect(() => {
    const timer = window.setTimeout(() => {
      setMessage((current) => current || "Target expired");
    }, 30_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  function review(action: InputAction) {
    setMessage("Confirm in dialog…");
    reviewInput(id, action)
      .then((done) => {
        const success = action === "click" ? "Clicked once" : "Typed once";
        setMessage(done ? success : "Cancelled");
      })
      .catch((error: unknown) => {
        setMessage(typeof error === "string" ? error : "Action unavailable. Ask again.");
      });
  }
  if (message) return <output className="input-result">{message}</output>;
  return (
    <>
      <button
        type="button"
        className="review-input"
        title="Review a single left click"
        onClick={() => {
          review("click");
        }}
      >
        Click…
      </button>
      <button
        type="button"
        className="review-input"
        title="Enter text for the marked field"
        onClick={() => {
          review("type");
        }}
      >
        Type…
      </button>
    </>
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
        <InputActions key={answer.clickId} id={answer.clickId} />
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
