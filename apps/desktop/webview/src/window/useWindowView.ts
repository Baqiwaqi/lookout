import * as React from "react";
import { useWindowSize } from "./useWindowSize";
import { closeWindow } from "./window.ipc";

export function useWindowView() {
  const [error, setError] = React.useState("");
  const { expanded, fit, resize } = useWindowSize(setError);
  const [settings, setSettings] = React.useState(false);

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
