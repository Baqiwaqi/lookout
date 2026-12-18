import type { AssistantMode, Delivery } from "./conversation.generated";

export type LiveSession = {
  readonly id: number;
  readonly seconds: number;
  readonly delivery: Delivery;
};

const label =
  /^(?:search|settings|preferences|extensions|terminal|downloads|notifications|profile|history|passwords|bookmarks|save(?: as)?|open|close|cancel|delete|edit|file|undo|redo|share|send|submit|sign (?:in|out)|log (?:in|out)|new tab|download|upload|next|back|refresh|print|copy|paste)$/u;
const control =
  /\b(?:button|icon|menu|toolbar|sidebar|tab|checkbox|toggle|slider|field|dropdown|link|panel|search bar|input box)\b/u;

function pointing(draft: string) {
  const text = draft
    .trim()
    .toLowerCase()
    .replaceAll(/\s+/gu, " ")
    .replace(/[?!.]+$/u, "");
  if (label.test(text) || /^"[^"]+"$/u.test(text)) return true;
  if (/\b(?:how|why|explain|describe|compare|summari[sz]e|what|when|who|whether)\b/u.test(text))
    return false;
  const request =
    text
      .split(/[.!?] /u)
      .at(-1)
      ?.replace(/^(?:(?:can|could|would) you )?(?:please )?/u, "") ?? "";
  if (/^point (?:to|at|out) .+/u.test(request)) return true;
  if (
    /^(?:is|are|can|could|should|do|does|did|will|would|which|help|tell|write|create|fix) /u.test(
      request,
    )
  )
    return false;
  const target =
    /^(?:find|locate|show me|where (?:is|are)|where['’]s|where can i find) (?:the )?(.+)$/u.exec(
      request,
    )?.[1];
  if (target === undefined)
    return /^(?:[\w-]+ ){0,3}(?:button|icon|menu|tab|checkbox|field)$/u.test(request);
  return (
    label.test(target) ||
    control.test(target) ||
    target.includes('"') ||
    /\b(?:on (?:my |the )?screen|on (?:my |the )?desktop)\b/u.test(target) ||
    (/^(?:find|locate) (?!out |a |an |me |the best |the cause )/u.test(request) &&
      target.split(" ").length <= 3)
  );
}

export function routeQuestion(mode: AssistantMode, draft: string, session?: LiveSession) {
  const local = mode === "local" || (mode === "auto" && pointing(draft));
  if (!session) return { local, liveId: null };
  const allowed = local
    ? session.delivery === "local" || session.delivery === "both"
    : session.delivery !== "local";
  return { local, liveId: allowed ? session.id : null };
}
