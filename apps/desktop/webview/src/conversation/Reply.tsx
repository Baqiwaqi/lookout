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

const confirming = "Confirm in dialog…";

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
    update(id, confirming);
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
  function waiting(id: string) {
    const status = message(id);
    return status === "" || status === confirming;
  }
  return { message, start, waiting };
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

function after(word: string, count: number) {
  return count > 0 ? `${word} after ${stepCount(count)}.` : `${word}.`;
}

const endings: Record<Ending, (count: number) => string> = {
  answered: (count) => after("Done", count),
  stuck: (count) => after("Stuck", count),
  declined: () => "Stopped. The step was not confirmed.",
  budget: () => "Stopped after 25 steps. Ask again to continue.",
  failures: () => "Stopped. Three steps in a row could not be completed.",
  needs_live: (count) =>
    `${after("Stopped", count)} Turn on Live screen and ask again to continue.`,
  live_ended: () => "Stopped. Live screen ended.",
  stopped: (count) => after("Stopped", count),
};

function endingText(answer: Answer) {
  if (answer.ending === null) return "";
  if (answer.ending === "answered" && answer.steps.length === 0) return "";
  return endings[answer.ending](answer.completed);
}

type Child = {
  readonly parentElement: {
    readonly scrollHeight: number;
    readonly scrollTo: (left: number, top: number) => void;
  } | null;
};

function toBottom(node: Child | null) {
  const box = node?.parentElement;
  box?.scrollTo(0, box.scrollHeight);
}

function stepResult(step: TaskStep, review: Review) {
  if (step.clickId === null) return "Not available. It needs a visible target on X11.";
  return review.message(step.clickId);
}

function Steps({
  steps,
  review,
}: {
  readonly steps: readonly TaskStep[];
  readonly review: Review;
}) {
  if (steps.length === 0) return null;
  return (
    <ol className="task-steps">
      {steps.map((step) => {
        const result = stepResult(step, review);
        return (
          <li key={step.number}>
            Step {step.number}: {step.text}
            {result && ` · ${result}`}
          </li>
        );
      })}
    </ol>
  );
}

type Loaded = { readonly currentTarget: Child };

function Buttons({ answer, review }: { readonly answer: Answer; readonly review: Review }) {
  if (answer.marker === null || answer.clickId === null) return null;
  return <InputActions id={answer.clickId} proposal={answer.proposal} review={review} />;
}

function Latest({
  answer,
  current,
  review,
}: {
  readonly answer: Answer;
  readonly current: TaskStep | undefined;
  readonly review: Review;
}) {
  const task = answer.steps.length > 0;
  const ended = endingText(answer);
  if (current)
    return (
      <p key={current.number} className="task-step" ref={toBottom}>
        <Buttons answer={answer} review={review} />
        Step {current.number}: {current.text}
        {current.clickId === null && ` · ${stepResult(current, review)}`}
      </p>
    );
  if (!ended) return null;
  return (
    <p className="task-ending" ref={task ? toBottom : undefined}>
      {task && <Buttons answer={answer} review={review} />}
      {ended}
    </p>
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
  const task = answer.steps.length > 0;
  const current = answer.ending === null ? answer.steps.at(-1) : undefined;
  return (
    <output className="answer">
      {answer.marker !== null && answer.ending !== null && (
        <button type="button" className="dismiss" onClick={dismiss}>
          Hide preview
        </button>
      )}
      {!task && <Buttons answer={answer} review={review} />}
      <span>
        {local ? "On this PC" : answer.usedScreen ? "Screen shared" : "Text only"} ·{" "}
        {answer.question}
      </span>
      <Steps steps={current ? answer.steps.slice(0, -1) : answer.steps} review={review} />
      {answer.marker !== null && (
        <img
          className="marker"
          src={`data:image/png;base64,${answer.marker}`}
          alt="The red ring marks the suggested location on the shared screenshot."
          draggable={false}
          onLoad={
            task
              ? ({ currentTarget }: Loaded) => {
                  toBottom(currentTarget);
                }
              : undefined
          }
        />
      )}
      <Latest answer={answer} current={current} review={review} />
      {answer.text}
    </output>
  );
}
