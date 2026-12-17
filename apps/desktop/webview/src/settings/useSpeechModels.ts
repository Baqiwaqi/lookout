import * as React from "react";
import type { Language, SpeechModel, SpeechSettings } from "./settings.generated";
import {
  cancelDownload,
  changeLanguage,
  downloadModel,
  removeModel,
  selectModel,
  speechSettings,
} from "./settings.ipc";

type Settings = Readonly<Omit<SpeechSettings, "models">> & {
  readonly models: readonly Readonly<SpeechModel>[];
};
type Progress = { readonly id: string; readonly percent: number };

function errorMessage(error: unknown) {
  return typeof error === "string" ? error : "Could not update speech settings.";
}

export function useSpeechModels() {
  const [settings, setSettings] = React.useState<Settings>();
  const [error, setError] = React.useState("");
  const [progress, setProgress] = React.useState<Progress>();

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

  return {
    settings,
    error,
    progress,
    download(id: string) {
      setProgress({ id, percent: 0 });
      update(() =>
        downloadModel(id, (percent) => {
          setProgress((current) => (current?.id === id ? { id, percent } : current));
        }).finally(() => {
          setProgress(undefined);
        }),
      );
    },
    cancel() {
      update(cancelDownload);
    },
    select(id: string) {
      update(() => selectModel(id));
    },
    remove(id: string) {
      update(() => removeModel(id));
    },
    language(language: Language) {
      update(() => changeLanguage(language));
    },
  };
}
