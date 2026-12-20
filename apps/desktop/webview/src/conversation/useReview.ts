import * as React from "react";
import type { InputAction } from "./conversation.generated";
import { reviewInput } from "./conversation.ipc";
import {
  confirming,
  expired,
  reviewFailed,
  reviewed,
  type ReviewStatus,
} from "./conversationState";

const lifetime = 30_000;

export function useReview(clickId: string | null) {
  const [statuses, setStatuses] = React.useState<Readonly<Record<string, ReviewStatus>>>({});
  React.useEffect(() => {
    const timer = window.setTimeout(() => {
      if (clickId === null) return;
      setStatuses((current) => (clickId in current ? current : { ...current, [clickId]: expired }));
    }, lifetime);
    return () => {
      window.clearTimeout(timer);
    };
  }, [clickId]);

  function update(id: string, next: ReviewStatus) {
    setStatuses((current) => ({ ...current, [id]: next }));
  }

  function start(id: string, action: InputAction) {
    update(id, confirming);
    reviewInput(id, action)
      .then((done) => {
        update(id, reviewed(action, done));
      })
      .catch((error: unknown) => {
        update(id, reviewFailed(error));
      });
  }

  function status(id: string): ReviewStatus | undefined {
    return statuses[id];
  }

  return { status, start };
}

export type Review = Readonly<ReturnType<typeof useReview>>;
