import type { Language, SpeechModel } from "./settings.generated";
import { changeLanguage, removeModel, selectModel } from "./settings.ipc";
import { useModelDownload } from "./useModelDownload";
import { useSpeechSettings } from "./useSpeechSettings";

export function useSpeechModels() {
  const { settings, error, update } = useSpeechSettings();
  const { progress, download, cancel } = useModelDownload(update);

  function select(id: string) {
    update(() => selectModel(id));
  }

  function remove(id: string) {
    update(() => removeModel(id));
  }

  function language(next: Language) {
    update(() => changeLanguage(next));
  }

  const canDictate = Boolean(settings?.selected) || settings?.external === true;
  return { settings, error, progress, canDictate, download, cancel, select, remove, language };
}

export type SpeechLibrary = Readonly<ReturnType<typeof useSpeechModels>>;

export type ModelProps = { readonly model: Readonly<SpeechModel>; readonly library: SpeechLibrary };
