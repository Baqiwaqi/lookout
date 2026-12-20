import * as React from "react";
import { Composer } from "./Composer";
import type { Answer } from "./conversationState";
import { Reply } from "./Reply";
import { useConversation } from "./useConversation";
import "./conversation.css";

type Props = {
  readonly session: number;
  readonly asks: boolean;
  readonly local: boolean;
  readonly canDictate: boolean;
  readonly notice: string;
  readonly expanded: boolean;
  readonly showReply: boolean;
  readonly fit: (height: number) => void;
};

function compactHeight(answer: Answer | null) {
  if (answer === null) return 132;
  return answer.ending === null || answer.marker === null ? 260 : 348;
}

export function Conversation({ session, asks, fit, showReply, expanded, ...composer }: Props) {
  const conversation = useConversation(session, asks);
  const { answer } = conversation;
  const height = compactHeight(answer);
  React.useEffect(() => {
    fit(height);
  }, [fit, height]);

  return (
    <>
      {showReply && answer && (
        <Reply answer={answer} review={conversation.review} dismiss={conversation.dismiss} />
      )}
      <Composer conversation={conversation} rows={expanded ? 3 : 1} {...composer} />
    </>
  );
}
