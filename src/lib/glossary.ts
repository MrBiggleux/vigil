// Plain-language explanations of the jargon used by Task Manager and the
// Sysinternals tools. Each entry says where you would find it elsewhere.
// The texts live in the insights namespace (src/i18n/<lang>/insights.ts);
// this file only gives the order.

import type { Messages } from "../i18n";

type Texts = Messages["insights"]["glossary"];
export type GlossaryId = keyof Texts;
export type GlossaryEntry = Texts[GlossaryId] & { id: GlossaryId };

const ORDER: GlossaryId[] = ["cpu", "ram", "commit", "pagefile", "compression", "cache", "process", "disk", "kernel"];

/** The glossary in the given language (pass `useT()` or `getT()`). */
export function glossary(t: Messages): GlossaryEntry[] {
  return ORDER.map((id) => ({ id, ...t.insights.glossary[id] }));
}
