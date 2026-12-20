import * as React from "react";
import type { AskOutcome } from "./conversation.generated";
import { dismissOverlay } from "./conversation.ipc";
import { advance, asked, type Answer } from "./conversationState";
import { stepWaiting } from "./reviewStatus";
import { useRequest, type Request } from "./useRequest";
import { useReview, type Review } from "./useReview";

export function useConversation(session: number, asks: boolean) {
  const [answer, setAnswer] = React.useState<Answer | null>(null);
  const review: Review = useReview(answer?.clickId ?? null);
  const request: Request = useRequest(session, (outcome: Readonly<AskOutcome>) => {
    setAnswer((current) => current && advance(current, outcome));
    if (outcome.kind === "step" && outcome.click_id !== null)
      review.start(outcome.click_id, outcome.proposal, stepWaiting(asks));
    if (outcome.kind === "cancelled" || outcome.kind === "error") dismissOverlay();
  });

  React.useEffect(() => dismissOverlay, []);

  function send(question: string, onAnswered: () => void) {
    if (request.send(question, onAnswered)) setAnswer(asked(question));
  }

  function dismiss() {
    dismissOverlay();
    setAnswer((current) => current && { ...current, marker: null, clickId: null, proposal: null });
  }

  return { answer, review, request, send, dismiss };
}

export type Conversation = Readonly<ReturnType<typeof useConversation>>;
