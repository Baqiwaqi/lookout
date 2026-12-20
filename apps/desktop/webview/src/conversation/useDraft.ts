import * as React from "react";
import { usePushToTalk } from "../voice/usePushToTalk";
import type { Conversation } from "./useConversation";

type Key = Readonly<Pick<React.KeyboardEvent, "key" | "shiftKey" | "repeat" | "preventDefault">> & {
  readonly nativeEvent: Readonly<Pick<KeyboardEvent, "isComposing">>;
};

function useFocusedField(pending: boolean) {
  const field = React.useRef<HTMLTextAreaElement>(null);
  React.useLayoutEffect(() => {
    if (!pending) field.current?.focus();
  }, [pending]);
  return field;
}

export function useDraft(conversation: Conversation) {
  const { request } = conversation;
  const field = useFocusedField(request.pending);
  const [text, setText] = React.useState("");
  const append = React.useCallback(
    (spoken: string) => {
      setText((current) => current + (/\S$/u.test(current) ? " " : "") + spoken);
      field.current?.focus();
    },
    [field],
  );
  const voice = usePushToTalk(append, request.pending);
  const disabled = !text.trim() || voice.status !== "idle" || request.pending;

  function change() {
    voice.clearError();
    request.setError("");
    setText(field.current?.value ?? "");
  }

  function send() {
    if (disabled) return;
    voice.clearError();
    conversation.send(text, () => {
      setText("");
    });
  }

  function keyDown(event: Key) {
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (!event.repeat) send();
  }

  return { field, text, voice, disabled, change, send, keyDown };
}
