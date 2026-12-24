export type Word = { text: string; translation: string; lemma?: string };
export type Sentence = { original: string; translation: string; words: Word[] };
export type Card =
  | { kind: "entity"; name: string; category: string; description: string; markdown?: string; facts?: { label: string; value: string }[] }
  | { kind: "text"; title?: string; text: string }
  | { kind: "markdown"; title: string; summary?: string; markdown: string }
  | { kind: "bilingual"; title?: string; sourceLanguage: string; targetLanguage: string; sentences: Sentence[] }
  | { kind: "image"; assetId: string; alt: string; text: string };
