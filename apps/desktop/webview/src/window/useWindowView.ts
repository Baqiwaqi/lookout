import * as React from "react";
import { closeWindow, resizeWindow } from "./window.ipc";

const panel = window.matchMedia("(min-height: 360px)");

function watchPanel(notify: () => void) {
  panel.addEventListener("change", notify);
  return () => {
    panel.removeEventListener("change", notify);
  };
}

export function useWindowView() {
  const expanded = React.useSyncExternalStore(watchPanel, () => panel.matches);
  const height = React.useRef(132);
  const [settings, setSettings] = React.useState(false);
  const [error, setError] = React.useState("");

  const fit = React.useCallback((next: number) => {
    height.current = next;
    if (panel.matches) return;
    resizeWindow(false, next).catch(() => {
      setError("Expand to see the answer.");
    });
  }, []);

  function resize(expand: boolean) {
    setError("");
    resizeWindow(expand, height.current).catch(() => {
      setError("Could not resize the window.");
    });
  }

  function toggleSettings() {
    if (expanded) {
      setSettings(!settings);
      return;
    }
    setSettings(true);
    resize(true);
  }

  function close() {
    closeWindow().catch(() => {
      setError("Could not close the window.");
    });
  }

  return {
    expanded,
    settings: settings && expanded,
    error,
    fit,
    toggleSize: () => {
      resize(!expanded);
    },
    toggleSettings,
    close,
  };
}

export type WindowView = Readonly<ReturnType<typeof useWindowView>>;
