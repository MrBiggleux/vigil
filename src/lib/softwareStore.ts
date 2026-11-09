// Last software scan seen, for the AI context.
import type { Policy, SoftwareApp } from "./software";

let apps: SoftwareApp[] = [];
let policies: Record<string, Policy> = {};
export function setSoftwareSnapshot(a: SoftwareApp[], p: Record<string, Policy>) {
  apps = a;
  policies = p;
}
export const softwareSnapshot = () => ({ apps, policies });
