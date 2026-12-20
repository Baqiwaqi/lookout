import assert from "node:assert/strict";
import { test } from "node:test";
import {
  consent,
  countdown,
  endNotice,
  startFailure,
  stepsNote,
  unconfigured,
} from "../src/session/sessionState.ts";
import { composerHint } from "../src/conversation/composerHint.ts";

await test("the countdown shows minutes and padded seconds", () => {
  assert.equal(countdown(1800), "30:00");
  assert.equal(countdown(65), "1:05");
  assert.equal(countdown(-3), "0:00");
});

await test("the consent line names the agent or says the screen stays on this PC", () => {
  assert.equal(
    consent({ name: "Codex", local: false }),
    "Lookout shares your screen with Codex after you confirm.",
  );
  assert.match(consent({ name: "Local", local: true }), /stays on this PC/u);
  assert.equal(consent(null), "Lookout shares your screen after you confirm.");
});

await test("the header notes a session that carries out steps without asking", () => {
  assert.equal(stepsNote(true), null);
  assert.deepEqual(stepsNote(false), {
    label: "All steps allowed",
    title: "Steps run without asking until the session ends.",
  });
});

await test("without a configured model the idle line says how to set one and start is off", () => {
  const none = { name: null, local: false };
  assert.equal(consent(none), "No model is configured. Check LOOKOUT_AGENT or LOOKOUT_MODEL.");
  assert.ok(unconfigured(none));
  assert.ok(!unconfigured({ name: "Codex", local: false }));
  assert.ok(!unconfigured(null));
});

await test("a session that ends by itself says so and a capture failure is an error", () => {
  assert.equal(endNotice({ kind: "ended" }, true), null);
  assert.deepEqual(endNotice({ kind: "ended" }, false), {
    text: "The session ended.",
    failed: false,
  });
  assert.equal(endNotice({ kind: "failed" }, true)?.failed, true);
  assert.equal(startFailure("Screen sharing was refused.").text, "Screen sharing was refused.");
  assert.equal(startFailure(null).text, "Could not start the session.");
});

await test("the composer hint follows voice, request and dictation state", () => {
  const idle = { pending: false, phase: null, voice: "idle", canDictate: true } as const;
  assert.equal(composerHint(idle), "Enter to send · Hold F8 to talk");
  assert.match(composerHint({ ...idle, canDictate: false }), /speech model/u);
  assert.equal(composerHint({ ...idle, pending: true }), "Working… Esc to stop");
  assert.equal(
    composerHint({ ...idle, pending: true, phase: 2 }),
    "Step 2 of up to 25 · Esc to stop",
  );
  assert.match(composerHint({ ...idle, voice: "listening" }), /^Listening/u);
});
