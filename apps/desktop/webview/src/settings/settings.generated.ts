export type Language = "auto" | "dutch" | "english";

export type SpeechModel = { id: string, name: string, bytes: number, installed: boolean, };

export type SpeechSettings = { models: Array<SpeechModel>, selected: string | null, external: boolean, language: Language, };
