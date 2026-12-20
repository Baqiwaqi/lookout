import type { AskErrorCode, AskOutcome, InputAction, TaskEnding } from "./conversation.generated";

const doneLabels: Record<InputAction, string> = {
  click: "Clicked once",
  type: "Typed once",
  enter: "Pressed Enter once",
  open: "Opened once",
};

const errors: Record<AskErrorCode, string> = {
  empty_question: "Enter a question.",
  busy: "Wait for the current answer.",
  model_not_configured: "Set LOOKOUT_AGENT=codex or LOOKOUT_MODEL.",
  codex_failed: "Codex could not return a valid reply. Try again or check your login.",
  local_failed: "Local vision failed. Try the exact label or check the local model.",
  live_unavailable: "The session cannot see the screen. End it and start again.",
  capture_failed: "Capture failed. Check gnome-screenshot.",
  request_failed: "Lookout could not get a valid reply.",
};

const endings: Record<Ending, (count: number) => string> = {
  answered: (count) => after("Done", count),
  stuck: (count) => after("Stuck", count),
  declined: () => "Stopped. The step was not confirmed.",
  budget: () => "Stopped after 25 steps. Ask again to continue.",
  failures: () => "Stopped. Three steps in a row could not be completed.",
  live_ended: () => "Stopped. The session ended.",
  stopped: (count) => after("Stopped", count),
};

export const confirming: ReviewStatus = {
  state: "waiting",
  text: "Waiting for your confirmation in the dialog",
};

export const expired: ReviewStatus = { state: "failed", text: "Target expired. Ask again." };

export const unavailable = "Not available. It needs a visible target on X11.";

type Ending = TaskEnding | "stopped";

export type TaskStep = {
  readonly number: number;
  readonly text: string;
  readonly clickId: string | null;
};

export type Answer = {
  readonly question: string;
  readonly text: string;
  readonly marker: string | null;
  readonly clickId: string | null;
  readonly proposal: InputAction | null;
  readonly steps: readonly TaskStep[];
  readonly completed: number;
  readonly ending: Ending | null;
};

type ReviewState = "waiting" | "done" | "failed";

export type ReviewStatus = { readonly state: ReviewState; readonly text: string };

type Outcome = Readonly<AskOutcome>;
type StepOutcome = Extract<Outcome, { kind: "step" }>;
type AnswerOutcome = Extract<Outcome, { kind: "answer" }>;

export function asked(question: string): Answer {
  return {
    question,
    text: "",
    marker: null,
    clickId: null,
    proposal: null,
    steps: [],
    completed: 0,
    ending: null,
  };
}

export function advance(answer: Answer, outcome: Outcome): Answer | null {
  if (outcome.kind === "delta") return { ...answer, text: answer.text + outcome.text };
  if (outcome.kind === "working") return { ...answer, text: "" };
  if (outcome.kind === "step") return withStep(answer, outcome);
  if (outcome.kind === "answer") return answered(answer, outcome);
  return answer.steps.length > 0 ? ended(answer, "stopped", outcome.steps) : null;
}

export function isFinal(outcome: Outcome) {
  return outcome.kind !== "delta" && outcome.kind !== "working" && outcome.kind !== "step";
}

export function phaseOf(outcome: Outcome) {
  if (outcome.kind === "working") return outcome.step;
  if (outcome.kind === "step") return outcome.number;
  return null;
}

export function askError(outcome: Outcome) {
  return outcome.kind === "error" ? errors[outcome.code] : "";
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
  if (step.clickId === null) return { state: "failed", text: unavailable };
  const current = status ?? confirming;
  if (finished && current.state === "waiting") return { state: "failed", text: "Not carried out" };
  return current;
}

export function endingText(answer: Answer) {
  if (answer.ending === null) return "";
  if (answer.ending === "answered" && answer.steps.length === 0) return "";
  return endings[answer.ending](answer.completed);
}

export function pointsAt(answer: Answer): answer is Answer & { readonly clickId: string } {
  return answer.ending !== null && answer.marker !== null && answer.clickId !== null;
}

function withStep(answer: Answer, outcome: StepOutcome): Answer {
  const step = { number: outcome.number, text: outcome.text, clickId: outcome.click_id };
  return {
    ...answer,
    text: "",
    marker: outcome.marker,
    clickId: outcome.click_id,
    proposal: outcome.proposal,
    steps: [...answer.steps, step],
  };
}

function answered(answer: Answer, outcome: AnswerOutcome): Answer {
  if (outcome.ending !== "answered" && outcome.ending !== "stuck")
    return ended(answer, outcome.ending, outcome.steps);
  return {
    ...answer,
    text: outcome.text,
    marker: outcome.marker,
    clickId: outcome.click_id,
    proposal: null,
    completed: outcome.steps,
    ending: outcome.ending,
  };
}

function ended(answer: Answer, ending: Ending, completed: number): Answer {
  return { ...answer, text: "", clickId: null, proposal: null, completed, ending };
}

function after(word: string, count: number) {
  return count > 0 ? `${word} after ${stepCount(count)}.` : `${word}.`;
}

function stepCount(count: number) {
  return `${count} ${count === 1 ? "step" : "steps"}`;
}
