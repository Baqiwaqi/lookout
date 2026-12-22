import * as React from "react";
import type { ModelProps } from "./useSpeechModels";

export function DownloadButton({ model, library }: ModelProps) {
  const { id, name } = model;
  const progress = library.progress;
  if (progress?.id === id)
    return (
      <button
        type="button"
        className="download-cancel"
        onClick={() => {
          library.cancel();
        }}
        title="Cancel download"
      >
        {progress.percent}% · Cancel
      </button>
    );
  return (
    <button
      type="button"
      className="install"
      disabled={Boolean(progress)}
      aria-label={`Download ${name}`}
      title={`Download ${name}`}
      onClick={() => {
        library.download(id);
      }}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4" />
      </svg>
    </button>
  );
}
