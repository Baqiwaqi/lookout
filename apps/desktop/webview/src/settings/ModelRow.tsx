import * as React from "react";
import { DownloadButton } from "./DownloadButton";
import { InstalledModel } from "./InstalledModel";
import type { ModelProps } from "./useSpeechModels";

export function ModelRow({ model, library }: ModelProps) {
  const downloading = library.progress?.id === model.id;
  return (
    <li>
      <div className="model-name">
        <strong>{model.name}</strong>
        {model.id === "cohere-transcribe-2.0-nano" && <span>Recommended</span>}
      </div>
      <span className="model-size">{Math.round(model.bytes / 1_000_000)} MB</span>
      {model.installed ? (
        <InstalledModel model={model} library={library} />
      ) : (
        <DownloadButton model={model} library={library} />
      )}
      {downloading && (
        <progress
          aria-label={`Downloading ${model.name}`}
          value={library.progress?.percent}
          max={100}
        />
      )}
    </li>
  );
}
