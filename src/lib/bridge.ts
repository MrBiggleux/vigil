// The assistant window of the native version (vigil-assistant): a separate
// process hosting only the AI panel, talking to Rust over wry's IPC instead
// of Tauri. The bridge object is installed before the page loads
// (vigil-assistant/src/bridge.js).

interface VigilBridge {
  call<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  channel(onMessage: (message: unknown) => void): number;
  closeChannel(id: number): void;
  on(event: string, callback: (payload: unknown) => void): () => void;
}

export interface AssistantInfo {
  lang: string;
  theme: "dark" | "light";
  protocol: number;
  /** Simulated provider (the native app's VIGIL_MOCK=1): nothing is sent. */
  mock: boolean;
}

declare global {
  interface Window {
    __VIGIL_ASSISTANT__?: AssistantInfo;
    __vigil?: VigilBridge;
  }
}

export const assistantInfo: AssistantInfo | null = (typeof window !== "undefined" && window.__VIGIL_ASSISTANT__) || null;
export const isAssistant = assistantInfo !== null && typeof window !== "undefined" && !!window.__vigil;

export function bridge(): VigilBridge {
  if (!window.__vigil) throw new Error("No assistant bridge");
  return window.__vigil;
}
