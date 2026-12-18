import assert from "node:assert/strict";
import { test } from "node:test";
import { routeQuestion } from "../src/conversation/routing.ts";

const local = { id: 8, seconds: 600, delivery: "local" } as const;
const both = { ...local, delivery: "both" } as const;

await test("Auto recognizes pointing requests and visible labels", () => {
  for (const draft of [
    "Search",
    "Save button",
    "Where can I find Extensions?",
    "Can you point at the close icon?",
    "  Save As! ",
    '"New Project"',
    "Where is the Save button?",
    "Can you please show me the settings icon?",
    "Find Sign in",
    "Locate the search bar",
    "I moved the window. Point to Search in its new position.",
  ]) {
    assert.deepEqual(routeQuestion("auto", draft, local), { local: true, liveId: 8 }, draft);
    assert.deepEqual(routeQuestion("auto", draft), { local: true, liveId: null }, draft);
  }
});

await test("Auto sends reasoning to the agent without a local-only image", () => {
  for (const draft of [
    "Why is Save disabled?",
    "Where is Amsterdam?",
    "How do I find the settings button?",
    "Show me how to save",
    "Find out why the search button is disabled",
    "Point to Save and explain what it does",
    "Explain this error",
    "Find a recipe",
    "Find the cause of the error",
    "Help",
    "Should I click this button?",
    "Is this a checkbox?",
    "What's on my screen?",
  ]) {
    assert.deepEqual(routeQuestion("auto", draft, local), { local: false, liveId: null }, draft);
    assert.deepEqual(routeQuestion("auto", draft, both), { local: false, liveId: 8 }, draft);
  }
});

await test("An Auto session can switch providers without changing the consent scope", () => {
  assert.deepEqual(routeQuestion("auto", "Search", both), { local: true, liveId: 8 });
  assert.deepEqual(routeQuestion("auto", "Explain", both), { local: false, liveId: 8 });
  assert.deepEqual(routeQuestion("auto", "Search", both), { local: true, liveId: 8 });
});

await test("Manual modes override the draft without reusing the wrong permission", () => {
  const agent = { ...local, delivery: "with_question" } as const;
  assert.deepEqual(routeQuestion("local", "Explain", agent), { local: true, liveId: null });
  assert.deepEqual(routeQuestion("agent", "Search", local), { local: false, liveId: null });
  assert.deepEqual(routeQuestion("agent", "Search", agent), { local: false, liveId: 8 });
});
