import * as React from "react";
import type { Language, SpeechModel } from "./settings.generated";
import type { useSpeechModels } from "./useSpeechModels";
import "./speech.css";

type Library = Readonly<ReturnType<typeof useSpeechModels>>;
type ModelRowProps = { readonly model: Readonly<SpeechModel>; readonly library: Library };
const languages: readonly Language[] = ["auto", "dutch", "english"];
const labels = { auto: "Auto-detect", dutch: "Dutch", english: "English" };

function Download({ model, library }: ModelRowProps) {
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

function Installed({ model, library }: ModelRowProps) {
  const { id } = model;
  const [confirm, setConfirm] = React.useState(false);
  if (confirm)
    return (
      <div className="model-actions">
        <button
          type="button"
          onClick={() => {
            setConfirm(false);
          }}
        >
          Keep
        </button>
        <button
          type="button"
          className="remove"
          onClick={() => {
            library.remove(id);
            setConfirm(false);
          }}
        >
          Remove
        </button>
      </div>
    );
  return (
    <InstalledActions
      model={model}
      library={library}
      requestRemoval={() => {
        setConfirm(true);
      }}
    />
  );
}

function InstalledActions({
  model,
  library,
  requestRemoval,
}: ModelRowProps & { readonly requestRemoval: () => void }) {
  const { id, name } = model;
  return (
    <div className="model-actions">
      {library.settings?.selected === id ? (
        <span className="selected">✓ Active</span>
      ) : (
        <button
          type="button"
          onClick={() => {
            library.select(id);
          }}
        >
          Use
        </button>
      )}
      <button
        type="button"
        title={`Remove ${name}`}
        aria-label={`Remove ${name}`}
        onClick={requestRemoval}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M4 6h16M9 6V3h6v3m-9 0 1 15h10l1-15M10 10v7m4-7v7" />
        </svg>
      </button>
    </div>
  );
}

function ModelRow({ model, library }: ModelRowProps) {
  const downloading = library.progress?.id === model.id;
  return (
    <li>
      <div className="model-name">
        <strong>{model.name}</strong>
        {model.id === "cohere-transcribe-2.0-nano" && <span>Recommended</span>}
      </div>
      <span className="model-size">{Math.round(model.bytes / 1_000_000)} MB</span>
      {model.installed ? (
        <Installed model={model} library={library} />
      ) : (
        <Download model={model} library={library} />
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

function ModelList({ library, query }: { readonly library: Library; readonly query: string }) {
  const matches = library.settings?.models.filter((model) =>
    model.name.toLowerCase().includes(query.trim().toLowerCase()),
  );
  if (!matches) return null;
  if (matches.length === 0) return <p>No matching models.</p>;
  const installed = matches.filter((model) => model.installed);
  const available = matches.filter((model) => !model.installed);
  return (
    <>
      {installed.length > 0 && (
        <>
          <h2>On this computer</h2>
          <ul>
            {installed.map((model) => (
              <ModelRow key={model.id} library={library} model={model} />
            ))}
          </ul>
        </>
      )}
      {available.length > 0 && (
        <>
          <h2>Available to download</h2>
          <ul>
            {available.map((model) => (
              <ModelRow key={model.id} library={library} model={model} />
            ))}
          </ul>
        </>
      )}
    </>
  );
}

export function SpeechModels({
  library,
  close,
}: {
  readonly library: Library;
  readonly close: () => void;
}) {
  const [query, setQuery] = React.useState("");
  const search = React.useRef<HTMLInputElement>(null);
  return (
    <div className="speech-models">
      <div className="speech-heading">
        <h1>Speech to text</h1>
        <button type="button" onClick={close}>
          Done
        </button>
      </div>
      <p>Hold F8 to dictate. Audio stays on this computer.</p>
      <SpokenLanguage library={library} />
      <div className="model-search">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="10" cy="10" r="7" />
          <path d="m15 15 6 6" />
        </svg>
        <input
          ref={search}
          type="search"
          aria-label="Search speech models"
          placeholder="Search models"
          onInput={() => {
            setQuery(search.current?.value ?? "");
          }}
        />
      </div>
      {library.error && <p role="alert">{library.error}</p>}
      {library.settings?.external === true && <p>Using the model from LOOKOUT_WHISPER_MODEL.</p>}
      <ModelList library={library} query={query} />
    </div>
  );
}

function SpokenLanguage({ library }: { readonly library: Library }) {
  return (
    <div className="language">
      Spoken language
      <div>
        {languages.map((lang) => (
          <button
            key={lang}
            type="button"
            aria-pressed={library.settings?.language === lang}
            onClick={() => {
              library.language(lang);
            }}
          >
            {labels[lang]}
          </button>
        ))}
      </div>
    </div>
  );
}
