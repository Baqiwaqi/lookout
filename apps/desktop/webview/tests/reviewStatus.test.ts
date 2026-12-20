import assert from "node:assert/strict";
import { test } from "node:test";
import {
  confirming,
  reviewFailed,
  reviewed,
  stepRow,
  stepWaiting,
} from "../src/conversation/reviewStatus.ts";

await test("step rows wait for the dialog, then show the review result", () => {
  const item = { number: 1, text: "Click Save", action: "click", clickId: "a" } as const;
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
    text: "Not available. It needs a visible target on X11.",
  });
  assert.deepEqual(stepRow({ ...item, action: "open", clickId: null }, undefined, false), {
    state: "failed",
    text: "No installed application has this name.",
  });
});

await test("a waiting step asks for the dialog or says it is being carried out", () => {
  const item = { number: 1, text: "Click Save", action: "click", clickId: "a" } as const;
  assert.equal(stepWaiting(true), confirming);
  assert.deepEqual(stepRow(item, stepWaiting(true), false), {
    state: "waiting",
    text: "Waiting for your confirmation in the dialog",
  });
  assert.deepEqual(stepRow(item, stepWaiting(false), false), {
    state: "waiting",
    text: "Carrying out this step",
  });
  assert.deepEqual(stepRow(item, stepWaiting(false), true), {
    state: "failed",
    text: "Not carried out",
  });
});

await test("review errors from the host are shown as they are", () => {
  assert.equal(
    reviewFailed("Target changed or expired. Ask again.").text,
    "Target changed or expired. Ask again.",
  );
  assert.equal(reviewFailed(new Error("x")).text, "Action unavailable. Ask again.");
});
