import * as React from "react";
import type { SpeechModel, SpeechSettings } from "./settings.generated";
import { speechSettings } from "./settings.ipc";

type Settings = Readonly<Omit<SpeechSettings, "models">> & {
  readonly models: readonly Readonly<SpeechModel>[];
};

function errorMessage(error: unknown) {
  return typeof error === "string" ? error : "Could not update speech settings.";
}

export function useSpeechSettings() {
  const [settings, setSettings] = React.useState<Settings>();
  const [error, setError] = React.useState("");

  const failed = React.useCallback((reason: unknown) => {
    setError(errorMessage(reason));
  }, []);
  React.useEffect(() => {
    speechSettings().then(setSettings).catch(failed);
  }, [failed]);

  function update(operation: () => Promise<void>) {
    setError("");
    operation().then(speechSettings).then(setSettings).catch(failed);
  }

  return { settings, error, update };
}
