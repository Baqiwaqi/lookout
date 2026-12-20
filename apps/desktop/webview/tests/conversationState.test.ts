import assert from "node:assert/strict";
import { test } from "node:test";
import {
  advance,
  asked,
  askError,
  confirming,
  endingText,
  isFinal,
  phaseOf,
  pointsAt,
  reviewFailed,
  reviewed,
  stepRow,
  unavailable,
  type Answer,
} from "../src/conversation/conversationState.ts";

function step(number: number, clickId: string | null, marker: string | null = null) {
  return {
    kind: "step",
    number,
    text: `Step ${number}`,
    marker,
    click_id: clickId,
    proposal: "click",
  } as const;
}

type Outcome = Parameters<typeof advance>[1];

function follow(...outcomes: readonly Outcome[]): Answer | null {
  let answer: Answer | null = asked("Open settings");
  for (const outcome of outcomes) answer = answer === null ? null : advance(answer, outcome);
  return answer;
}

function settled(...outcomes: readonly Outcome[]): Answer {
  const answer = follow(...outcomes);
  if (answer === null) throw new Error("The answer was cleared.");
  return answer;
}

await test("a step becomes the latest step with its marker and proposal", () => {
  const answer = settled(step(1, "a"), step(2, "b", "png"));
  assert.deepEqual(
    answer.steps.map((item) => item.clickId),
    ["a", "b"],
  );
  assert.equal(answer.marker, "png");
  assert.equal(answer.clickId, "b");
  assert.equal(answer.proposal, "click");
  assert.equal(answer.ending, null);
});

await test("an open step has no marker and keeps its click id", () => {
  const answer = settled({ ...step(1, "app"), proposal: "open" });
  assert.equal(answer.marker, null);
  assert.equal(answer.proposal, "open");
  assert.equal(answer.steps[0]?.clickId, "app");
});

await test("deltas stream into the text and a new step clears it", () => {
  const streamed = settled({ kind: "delta", text: "Hel" }, { kind: "delta", text: "lo" });
  assert.equal(streamed.text, "Hello");
  assert.equal(advance(streamed, step(1, "a"))?.text, "");
});

await test("a final answer ends the task with its text and pointer", () => {
  const answer = settled(step(1, "a"), {
    kind: "answer",
    text: "Done.",
    used_screen: true,
    marker: "png",
    click_id: "z",
    steps: 1,
    ending: "answered",
  });
  assert.equal(answer.text, "Done.");
  assert.equal(answer.ending, "answered");
  assert.equal(answer.proposal, null);
  assert.ok(pointsAt(answer));
  assert.equal(endingText(answer), "Done after 1 step.");
});

await test("a declined task keeps its steps and drops the pending target", () => {
  const answer = settled(step(1, "a"), {
    kind: "answer",
    text: "",
    used_screen: true,
    marker: null,
    click_id: null,
    steps: 0,
    ending: "declined",
  });
  assert.equal(answer.clickId, null);
  assert.equal(endingText(answer), "Stopped. The step was not confirmed.");
});

await test("cancelling or failing without steps clears the answer, with steps it stops", () => {
  assert.equal(follow({ kind: "cancelled", steps: 0 }), null);
  assert.equal(follow({ kind: "error", code: "busy", steps: 0 }), null);
  const stopped = settled(step(1, "a"), step(2, "b"), { kind: "cancelled", steps: 1 });
  assert.equal(stopped.ending, "stopped");
  assert.equal(endingText(stopped), "Stopped after 1 step.");
});

await test("a plain answer has no ending line", () => {
  const answer = settled({
    kind: "answer",
    text: "Hi",
    used_screen: false,
    marker: null,
    click_id: null,
    steps: 0,
    ending: "answered",
  });
  assert.equal(endingText(answer), "");
  assert.ok(!pointsAt(answer));
});

await test("the request phase follows working and step outcomes until the final outcome", () => {
  assert.equal(phaseOf({ kind: "working", step: 3 }), 3);
  assert.equal(phaseOf(step(4, "a")), 4);
  assert.equal(phaseOf({ kind: "delta", text: "x" }), null);
  assert.ok(!isFinal({ kind: "delta", text: "x" }));
  assert.ok(isFinal({ kind: "cancelled", steps: 0 }));
  assert.equal(askError({ kind: "error", code: "busy", steps: 0 }), "Wait for the current answer.");
  assert.equal(askError({ kind: "cancelled", steps: 0 }), "");
});

await test("step rows wait for the dialog, then show the review result", () => {
  const item = { number: 1, text: "Click Save", clickId: "a" };
  assert.deepEqual(stepRow(item, undefined, false), confirming);
  assert.deepEqual(stepRow(item, reviewed("open", true), false), {
    state: "done",
    text: "Opened once",
  });
  assert.deepEqual(stepRow(item, reviewed("type", false), false), {
    state: "failed",
    text: "Cancelled",
  });
  assert.deepEqual(stepRow(item, confirming, true), { state: "failed", text: "Not carried out" });
  assert.deepEqual(stepRow({ ...item, clickId: null }, undefined, false), {
    state: "failed",
    text: unavailable,
  });
});

await test("review errors from the host are shown as they are", () => {
  assert.equal(
    reviewFailed("Target changed or expired. Ask again.").text,
    "Target changed or expired. Ask again.",
  );
  assert.equal(reviewFailed(new Error("x")).text, "Action unavailable. Ask again.");
});
