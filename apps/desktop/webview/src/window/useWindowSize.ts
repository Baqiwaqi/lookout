import * as React from "react";
import { resizeWindow } from "./window.ipc";

const panel = window.matchMedia("(min-height: 360px)");

function watchPanel(notify: () => void) {
  panel.addEventListener("change", notify);
  return () => {
    panel.removeEventListener("change", notify);
  };
}

export function useWindowSize(report: (error: string) => void) {
  const expanded = React.useSyncExternalStore(watchPanel, () => panel.matches);
  const height = React.useRef(132);

  const fit = React.useCallback(
    (next: number) => {
      height.current = next;
      if (panel.matches) return;
      resizeWindow(false, next).catch(() => {
        report("Expand to see the answer.");
      });
    },
    [report],
  );

  function resize(expand: boolean) {
    report("");
    resizeWindow(expand, height.current).catch(() => {
      report("Could not resize the window.");
    });
  }

  return { expanded, fit, resize };
}
