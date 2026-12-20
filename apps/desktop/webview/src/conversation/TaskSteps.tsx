import * as React from "react";
import { stepRow, type Answer, type TaskStep } from "./conversationState";
import { Marker } from "./Marker";
import type { Review } from "./useReview";

function underReview(answer: Answer, step: TaskStep) {
  return answer.ending === null && answer.steps.at(-1) === step ? answer.marker : null;
}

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
  const marker = underReview(answer, step);
  return (
    <li data-state={row.state}>
      <span className="step-number" aria-hidden="true">
        {step.number}
      </span>
      <p>{step.text}</p>
      <small>{row.text}</small>
      {marker !== null && <Marker image={marker} />}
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
