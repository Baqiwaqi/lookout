import type { InputAction } from "./conversation.generated";
import type { TaskStep } from "./conversationState";

const doneLabels: Record<InputAction, string> = {
  click: "Clicked once",
  click_moving: "Clicked once",
  type: "Typed once",
  enter: "Pressed Enter once",
  scroll: "Scrolled",
  open: "Opened once",
};

export const confirming: ReviewStatus = {
  state: "waiting",
  text: "Waiting for your confirmation in the dialog",
};

const carryingOut: ReviewStatus = { state: "waiting", text: "Carrying out this step" };

export const expired: ReviewStatus = { state: "failed", text: "Target expired. Ask again." };

const noTarget = "Not available. It needs a visible target on X11.";
const noApplication = "No installed application has this name.";

type ReviewState = "waiting" | "done" | "failed";

export type ReviewStatus = { readonly state: ReviewState; readonly text: string };

export function stepWaiting(asks: boolean): ReviewStatus {
  return asks ? confirming : carryingOut;
}

export function reviewed(action: InputAction, done: boolean): ReviewStatus {
  return done
    ? { state: "done", text: doneLabels[action] }
    : { state: "failed", text: "Cancelled" };
}

export function reviewFailed(error: unknown): ReviewStatus {
  return {
    state: "failed",
    text: typeof error === "string" ? error : "Action unavailable. Ask again.",
  };
}

export function stepRow(
  step: TaskStep,
  status: ReviewStatus | undefined,
  finished: boolean,
): ReviewStatus {
  if (step.clickId === null)
    return { state: "failed", text: step.action === "open" ? noApplication : noTarget };
  const current = status ?? confirming;
  if (finished && current.state === "waiting") return { state: "failed", text: "Not carried out" };
  return current;
}
