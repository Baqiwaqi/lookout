import * as React from "react";
import { endingText, pointsAt, type Answer } from "./conversationState";
import { Marker } from "./Marker";
import { PointActions } from "./PointActions";
import { TaskSteps } from "./TaskSteps";
import type { Review } from "./useReview";

function Result({
  answer,
  review,
  dismiss,
}: {
  readonly answer: Answer;
  readonly review: Review;
  readonly dismiss: () => void;
}) {
  if (answer.ending === null || answer.marker === null) return null;
  return (
    <div className="result-preview">
      <Marker image={answer.marker} />
      <div>
        {pointsAt(answer) && <PointActions id={answer.clickId} review={review} />}
        <button type="button" className="quiet" onClick={dismiss}>
          Hide preview
        </button>
      </div>
    </div>
  );
}

export function Reply({
  answer,
  review,
  dismiss,
}: {
  readonly answer: Answer;
  readonly review: Review;
  readonly dismiss: () => void;
}) {
  const ending = endingText(answer);
  return (
    <output className="reply" aria-live="polite">
      <div>
        <h2>{answer.question}</h2>
        {answer.steps.length > 0 && <TaskSteps answer={answer} review={review} />}
        {ending && <p className="ending">{ending}</p>}
        {answer.text && <p className="text">{answer.text}</p>}
        <Result answer={answer} review={review} dismiss={dismiss} />
      </div>
    </output>
  );
}
