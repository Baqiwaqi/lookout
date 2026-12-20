import * as React from "react";
import type { Language } from "./settings.generated";
import type { SpeechLibrary } from "./useSpeechModels";

const languages: readonly Language[] = ["auto", "dutch", "english"];
const labels = { auto: "Auto-detect", dutch: "Dutch", english: "English" };

export function SpokenLanguage({ library }: { readonly library: SpeechLibrary }) {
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
