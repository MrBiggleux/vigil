// Last services list seen, for the AI context.
import type { ServiceRow } from "./services";

let snapshot: ServiceRow[] = [];
export const setServicesSnapshot = (rows: ServiceRow[]) => (snapshot = rows);
export const servicesSnapshot = () => snapshot;
