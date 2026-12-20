import * as React from "react";

export function ModelSearch({ search }: { readonly search: (query: string) => void }) {
  const field = React.useRef<HTMLInputElement>(null);
  return (
    <div className="model-search">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <circle cx="10" cy="10" r="7" />
        <path d="m15 15 6 6" />
      </svg>
      <input
        ref={field}
        type="search"
        aria-label="Search speech models"
        placeholder="Search models"
        onInput={() => {
          search(field.current?.value ?? "");
        }}
      />
    </div>
  );
}
