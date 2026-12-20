import * as React from "react";
import type { ModelProps } from "./useSpeechModels";

export function InstalledModel({ model, library }: ModelProps) {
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
            library.remove(model.id);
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
}: ModelProps & { readonly requestRemoval: () => void }) {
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
