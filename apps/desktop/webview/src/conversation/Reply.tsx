import * as React from "react";
import type { Answer, Ending, TaskStep } from "./Conversation";
import type { InputAction } from "./conversation.generated";
import { reviewInput } from "./conversation.ipc";

const actions: Record<InputAction, { label: string; title: string; done: string }> = {
  click: { label: "Click…", title: "Review a single left click", done: "Clicked once" },
  type: { label: "Type…", title: "Review text for the marked field", done: "Typed once" },
  enter: {
    label: "Enter…",
    title: "Review one Enter key press in the marked field",
    done: "Pressed Enter once",
  },
};

export function useReview(clickId: string | null) {
  const [statuses, setStatuses] = React.useState<Readonly<Record<string, string>>>({});
  React.useEffect(() => {
    const timer = window.setTimeout(() => {
      if (clickId === null) return;
      setStatuses((current) =>
        clickId in current ? current : { ...current, [clickId]: "Target expired. Ask again." },
      );
    }, 30_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [clickId]);
  function update(id: string, text: string) {
    setStatuses((current) => ({ ...current, [id]: text }));
  }
  function start(id: string, action: InputAction) {
    update(id, "Confirm in dialog…");
    reviewInput(id, action)
      .then((done) => {
        update(id, done ? actions[action].done : "Cancelled");
      })
      .catch((error: unknown) => {
        update(id, typeof error === "string" ? error : "Action unavailable. Ask again.");
      });
  }
  function message(id: string) {
    return statuses[id] ?? "";
  }
  return { message, start };
}

export type Review = Readonly<ReturnType<typeof useReview>>;

function InputActions({
  id,
  proposal,
  review,
}: {
  readonly id: string;
  readonly proposal: InputAction | null;
  readonly review: Review;
}) {
  const message = review.message(id);
  if (message) return <output className="input-result">{message}</output>;
  const choices: readonly InputAction[] = proposal ? [proposal] : ["click", "type"];
  return (
    <>
      {choices.map((action) => (
        <button
          key={action}
          type="button"
          className="review-input"
          title={actions[action].title}
          onClick={() => {
            review.start(id, action);
          }}
        >
          {actions[action].label}
        </button>
      ))}
    </>
  );
}

function stepCount(count: number) {
  return `${count} ${count === 1 ? "step" : "steps"}`;
}

const endings: Record<Ending, (count: number) => string> = {
  answered: (count) => (count > 0 ? `Done after ${stepCount(count)}.` : ""),
  stuck: (count) => (count > 0 ? `Stuck after ${stepCount(count)}.` : "Stuck."),
  declined: () => "Stopped. The step was not confirmed.",
  budget: () => "Stopped after 25 steps. Ask again to continue.",
  failures: () => "Stopped. Three steps in a row could not be completed.",
  needs_live: (count) =>
    `Stopped after ${stepCount(count)}. Turn on Live screen and ask again to continue.`,
  live_ended: () => "Stopped. Live screen ended.",
  stopped: (count) => `Stopped after ${stepCount(count)}.`,
};

function stepResult(step: TaskStep, review: Review) {
  if (step.clickId === null) return "Not available. It needs a visible target on X11.";
  return review.message(step.clickId);
}

function Steps({
  steps,
  running,
  review,
}: {
  readonly steps: readonly TaskStep[];
  readonly running: boolean;
  readonly review: Review;
}) {
  const current = running ? steps.at(-1) : undefined;
  const done = current ? steps.slice(0, -1) : steps;
  return (
    <>
      {done.length > 0 && (
        <ol className="task-steps">
          {done.map((step) => {
            const result = stepResult(step, review);
            return (
              <li key={step.number}>
                Step {step.number}: {step.text}
                {result && ` · ${result}`}
              </li>
            );
          })}
        </ol>
      )}
      {current && (
        <p className="task-step">
          Step {current.number}: {current.text}
          {current.clickId === null && ` · ${stepResult(current, review)}`}
        </p>
      )}
    </>
  );
}

export function Reply({
  answer,
  dismiss,
  local,
  review,
}: {
  readonly local: boolean;
  readonly review: Review;
  readonly answer: Answer;
  readonly dismiss: () => void;
}) {
  const ended = answer.ending === null ? "" : endings[answer.ending](answer.steps.length);
  return (
    <output className="answer">
      {answer.marker !== null && answer.ending !== null && (
        <button type="button" className="dismiss" onClick={dismiss}>
          Hide preview
        </button>
      )}
      {answer.marker !== null && answer.clickId !== null && (
        <InputActions id={answer.clickId} proposal={answer.proposal} review={review} />
      )}
      <span>
        {local ? "On this PC" : answer.usedScreen ? "Screen shared" : "Text only"} ·{" "}
        {answer.question}
      </span>
      <Steps steps={answer.steps} running={answer.ending === null} review={review} />
      {answer.marker !== null && (
        <img
          className="marker"
          src={`data:image/png;base64,${answer.marker}`}
          alt="The red ring marks the suggested location on the shared screenshot."
          draggable={false}
        />
      )}
      {ended && <p className="task-ending">{ended}</p>}
      {answer.text}
    </output>
  );
}
