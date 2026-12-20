import * as React from "react";

export type Trigger = "F8" | number;

type ShortcutEvent = Readonly<
  Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey" | "repeat">
> & {
  readonly preventDefault: () => void;
};

export function useShortcut(
  press: (key: Trigger) => void,
  release: (key: Trigger) => void,
  cancel: () => void,
) {
  const start = React.useEffectEvent(press);
  const stop = React.useEffectEvent(release);
  const abort = React.useEffectEvent(() => {
    cancel();
  });
  React.useEffect(() => {
    function keyDown(event: ShortcutEvent) {
      if (event.key === "Escape") abort();
      if (event.key !== "F8" || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey)
        return;
      event.preventDefault();
      if (!event.repeat) start("F8");
    }

    function keyUp(event: { readonly key: string }) {
      if (event.key === "F8") stop("F8");
    }

    window.addEventListener("keydown", keyDown);
    window.addEventListener("keyup", keyUp);
    window.addEventListener("blur", abort);
    window.addEventListener("pagehide", abort);
    return () => {
      window.removeEventListener("keydown", keyDown);
      window.removeEventListener("keyup", keyUp);
      window.removeEventListener("blur", abort);
      window.removeEventListener("pagehide", abort);
      abort();
    };
  }, []);
}
