import * as React from "react";
import type { SpeechModel } from "./settings.generated";
import { ModelRow } from "./ModelRow";
import type { SpeechLibrary } from "./useSpeechModels";

type GroupProps = {
  readonly title: string;
  readonly models: readonly Readonly<SpeechModel>[];
  readonly library: SpeechLibrary;
};

export function ModelList({
  library,
  query,
}: {
  readonly library: SpeechLibrary;
  readonly query: string;
}) {
  const matches = library.settings?.models.filter((model) =>
    model.name.toLowerCase().includes(query.trim().toLowerCase()),
  );
  if (!matches) return null;
  if (matches.length === 0) return <p>No matching models.</p>;
  return (
    <>
      <ModelGroup
        title="On this computer"
        models={matches.filter((model) => model.installed)}
        library={library}
      />
      <ModelGroup
        title="Available to download"
        models={matches.filter((model) => !model.installed)}
        library={library}
      />
    </>
  );
}

function ModelGroup({ title, models, library }: GroupProps) {
  if (models.length === 0) return null;
  return (
    <>
      <h2>{title}</h2>
      <ul>
        {models.map((model) => (
          <ModelRow key={model.id} library={library} model={model} />
        ))}
      </ul>
    </>
  );
}
