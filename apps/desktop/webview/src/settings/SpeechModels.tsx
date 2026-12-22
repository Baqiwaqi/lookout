import * as React from "react";
import { ModelList } from "./ModelList";
import { ModelSearch } from "./ModelSearch";
import { SpokenLanguage } from "./SpokenLanguage";
import type { SpeechLibrary } from "./useSpeechModels";
import "./speech.css";

export function SpeechModels({
  library,
  close,
}: {
  readonly library: SpeechLibrary;
  readonly close: () => void;
}) {
  const [query, setQuery] = React.useState("");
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
      <ModelSearch search={setQuery} />
      {library.error && <p role="alert">{library.error}</p>}
      {library.settings?.external === true && <p>Using the model from LOOKOUT_WHISPER_MODEL.</p>}
      <ModelList library={library} query={query} />
    </div>
  );
}
