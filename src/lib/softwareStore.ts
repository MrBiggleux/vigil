// Last software scan seen, for the AI context.
import type { Policy, SoftwareApp, SoftwareSettings } from "./software";

let apps: SoftwareApp[] = [];
let policies: Record<string, Policy> = {};
export function setSoftwareSnapshot(a: SoftwareApp[], p: Record<string, Policy>) {
  apps = a;
  policies = p;
}
export const softwareSnapshot = () => ({ apps, policies });

// Updates settings changed in the Settings dialog, for an open Updates view.
const settingsListeners = new Set<(s: SoftwareSettings) => void>();
export function publishSoftwareSettings(s: SoftwareSettings) {
  settingsListeners.forEach((l) => l(s));
}
export function onSoftwareSettings(listener: (s: SoftwareSettings) => void): () => void {
  settingsListeners.add(listener);
  return () => settingsListeners.delete(listener);
}
