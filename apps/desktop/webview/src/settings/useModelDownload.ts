import * as React from "react";
import { cancelDownload, downloadModel } from "./settings.ipc";

type Progress = { readonly id: string; readonly percent: number };

export function useModelDownload(update: (operation: () => Promise<void>) => void) {
  const [progress, setProgress] = React.useState<Progress>();

  function download(id: string) {
    setProgress({ id, percent: 0 });
    update(() =>
      downloadModel(id, (percent) => {
        setProgress((current) => (current?.id === id ? { id, percent } : current));
      }).finally(() => {
        setProgress(undefined);
      }),
    );
  }

  function cancel() {
    update(cancelDownload);
  }

  return { progress, download, cancel };
}
