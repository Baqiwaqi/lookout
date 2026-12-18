import * as React from "react";
import type { Answer } from "./Conversation";
import type { InputAction } from "./conversation.generated";
import { reviewInput } from "./conversation.ipc";

function useReview(id: string, proposal: InputAction | null) {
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
  const openProposal = React.useEffectEvent(review);
  const opened = React.useRef(false);
  React.useEffect(() => {
    if (proposal && !opened.current && document.hasFocus()) {
      opened.current = true;
      openProposal(proposal);
    }
  }, [proposal]);
  return { message, review };
}

function InputActions({
  id,
  proposal,
}: {
  readonly id: string;
  readonly proposal: InputAction | null;
}) {
  const { message, review } = useReview(id, proposal);
  if (message) return <output className="input-result">{message}</output>;
  const choices: readonly InputAction[] = proposal ? [proposal] : ["click", "type"];
  return (
    <>
      {choices.map((action) => (
        <button
          key={action}
          type="button"
          className="review-input"
          title={
            action === "click" ? "Review a single left click" : "Review text for the marked field"
          }
          onClick={() => {
            review(action);
          }}
        >
          {action === "click" ? "Click…" : "Type…"}
        </button>
      ))}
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
        <InputActions key={answer.clickId} id={answer.clickId} proposal={answer.proposal} />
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
      {answer.proposal !== null && answer.clickId === null
        ? "Input unavailable. Ask again with a visible target on X11."
        : answer.text}
    </output>
  );
}
