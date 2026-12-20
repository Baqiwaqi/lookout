import * as React from "react";
import type { Answer, TaskStep } from "./conversationState";
import { stepRow } from "./reviewStatus";
import type { Review } from "./useReview";

function StepItem({
  step,
  answer,
  review,
}: {
  readonly step: TaskStep;
  readonly answer: Answer;
  readonly review: Review;
}) {
  const status = step.clickId === null ? undefined : review.status(step.clickId);
  const row = stepRow(step, status, answer.ending !== null);
  return (
    <li data-state={row.state}>
      <span className="step-number" aria-hidden="true">
        {step.number}
      </span>
      <p>{step.text}</p>
      <small>{row.text}</small>
    </li>
  );
}

export function TaskSteps({
  answer,
  review,
}: {
  readonly answer: Answer;
  readonly review: Review;
}) {
  return (
    <ol className="steps" aria-label="Steps">
      {answer.steps.map((step) => (
        <StepItem key={step.number} step={step} answer={answer} review={review} />
      ))}
    </ol>
  );
}
