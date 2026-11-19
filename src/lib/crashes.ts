// The Crashes page of the native version: its investigation dossier (built in
// Rust from Windows' event logs, in English and without anything identifying)
// arrives as a `crashes` context section and goes into the AI prompt as is.

let dossier: string | null = null;

export const crashDossier = () => dossier;
export const setCrashDossier = (d: string | null) => {
  dossier = d;
};
