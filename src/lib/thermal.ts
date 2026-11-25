// Temperatures from the native app (a `thermal` context section): one line
// per sensor, already in English, for the AI prompt.

let lines: string[] = [];

export const thermalLines = () => lines;
export const setThermalLines = (l: string[] | null | undefined) => {
  lines = l ?? [];
};
