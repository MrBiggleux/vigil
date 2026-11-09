// Bridge to the Rust AI commands (src-tauri/src/ai). In browser preview mode a
// simulated assistant streams a canned answer so the UI can be worked on freely.

import { Channel, invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";

export type ProviderKind = "anthropic" | "openAi" | "gemini" | "local" | "copilot";

export interface AiSettings {
  provider: ProviderKind;
  models: Partial<Record<ProviderKind, string>>;
  openaiBaseUrl: string;
  localBaseUrl: string;
  liveAnalysis: boolean;
  copilotPath: string;
}

export interface CopilotAuth {
  /** env: a token variable or a token saved in Vigil · login: `copilot login` · gh: GitHub CLI */
  source: "env" | "login" | "gh";
  login: string | null;
  detail: string | null;
}

export interface CopilotStatus {
  installed: boolean;
  path: string | null;
  version: string | null;
  /** The account the CLI will use; null means a sign-in is needed. */
  auth: CopilotAuth | null;
}

export type LoginEvent =
  | { type: "code"; code: string; url: string }
  | { type: "line"; text: string }
  | { type: "done"; ok: boolean; message: string };

export interface AiSettingsView {
  settings: AiSettings;
  keys: Record<ProviderKind, boolean>;
}

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

export interface ChatRequest {
  requestId: string;
  provider: ProviderKind;
  model: string;
  system: string;
  messages: ChatMessage[];
}

export type ChatEvent =
  | { type: "delta"; text: string }
  | { type: "notice"; message: string }
  | { type: "error"; message: string }
  | { type: "done" };

export interface ProviderInfo {
  id: ProviderKind;
  name: string;
  vendor: string;
  needsKey: boolean;
  keyHint: string;
  modelHint: string;
}

export const PROVIDERS: ProviderInfo[] = [
  {
    id: "anthropic",
    name: "Claude",
    vendor: "Anthropic",
    needsKey: true,
    keyHint: "Create a key at console.anthropic.com → API keys.",
    modelHint: "claude-opus-5-5",
  },
  {
    id: "openAi",
    name: "OpenAI",
    vendor: "OpenAI or compatible",
    needsKey: true,
    keyHint: "Create a key at platform.openai.com → API keys. Any OpenAI-compatible endpoint works too.",
    modelHint: "Use “Load models” to pick one",
  },
  {
    id: "gemini",
    name: "Gemini",
    vendor: "Google",
    needsKey: true,
    keyHint: "Create a key at aistudio.google.com → Get API key.",
    modelHint: "Use “Load models” to pick one",
  },
  {
    id: "copilot",
    name: "Copilot",
    vendor: "GitHub · via Copilot CLI",
    needsKey: false,
    keyHint:
      "Usually not needed: sign in with GitHub above. Alternatively, a fine-grained token with the “Copilot Requests” permission (classic ghp_ tokens are not accepted).",
    modelHint: "auto",
  },
  {
    id: "local",
    name: "Local",
    vendor: "Ollama · LM Studio",
    needsKey: false,
    keyHint: "Nothing leaves your computer. A key is only needed if your server requires one.",
    modelHint: "e.g. llama3.2, qwen2.5…",
  },
];

export const providerInfo = (id: ProviderKind) => PROVIDERS.find((p) => p.id === id)!;

export interface AiService {
  getSettings(): Promise<AiSettingsView>;
  saveSettings(settings: AiSettings): Promise<void>;
  setApiKey(provider: ProviderKind, key: string): Promise<void>;
  listModels(provider: ProviderKind): Promise<string[]>;
  /** Starts streaming; returns a function that cancels the request. */
  chat(request: ChatRequest, onEvent: (event: ChatEvent) => void): () => void;
  copilotStatus(): Promise<CopilotStatus>;
  copilotLogin(onEvent: (event: LoginEvent) => void): Promise<void>;
  copilotLoginCancel(): Promise<void>;
  openGithub(url: string): Promise<void>;
}

class TauriAi implements AiService {
  getSettings() {
    return invoke<AiSettingsView>("ai_get_settings");
  }
  saveSettings(settings: AiSettings) {
    return invoke<void>("ai_save_settings", { settings });
  }
  setApiKey(provider: ProviderKind, key: string) {
    return invoke<void>("ai_set_api_key", { provider, key });
  }
  listModels(provider: ProviderKind) {
    return invoke<string[]>("ai_list_models", { provider });
  }
  chat(request: ChatRequest, onEvent: (event: ChatEvent) => void) {
    // A Channel streams ordered messages from Rust to this callback.
    const channel = new Channel<ChatEvent>();
    channel.onmessage = onEvent;
    invoke("ai_chat", { request, onEvent: channel }).catch((e) =>
      onEvent({ type: "error", message: String(e) }),
    );
    return () => void invoke("ai_cancel", { requestId: request.requestId });
  }
  copilotStatus() {
    return invoke<CopilotStatus>("copilot_status");
  }
  copilotLogin(onEvent: (event: LoginEvent) => void) {
    const channel = new Channel<LoginEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("copilot_login", { onEvent: channel });
  }
  copilotLoginCancel() {
    return invoke<void>("copilot_login_cancel");
  }
  openGithub(url: string) {
    return invoke<void>("open_github", { url });
  }
}

class PreviewAi implements AiService {
  private view: AiSettingsView = {
    settings: {
      provider: "anthropic",
      models: { anthropic: "claude-opus-5-5" },
      openaiBaseUrl: "https://api.openai.com/v1",
      localBaseUrl: "http://localhost:11434/v1",
      liveAnalysis: false,
      copilotPath: "",
    },
    keys: { anthropic: true, openAi: false, gemini: false, local: false, copilot: false },
  };

  async getSettings() {
    return structuredClone(this.view);
  }
  async saveSettings(settings: AiSettings) {
    this.view.settings = structuredClone(settings);
  }
  async setApiKey(provider: ProviderKind, key: string) {
    this.view.keys[provider] = key.trim().length > 0;
  }
  async listModels(provider: ProviderKind) {
    await new Promise((r) => setTimeout(r, 400));
    if (provider === "anthropic") return ["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"];
    if (provider === "copilot") return ["auto", "claude-sonnet-5.5", "claude-opus-5.5", "gpt-6.1-sol", "gemini-4-argon"];
    return ["preview-model-large", "preview-model-small"];
  }
  chat(request: ChatRequest, onEvent: (event: ChatEvent) => void) {
    const last = request.messages[request.messages.length - 1]?.content ?? "";
    const words = previewAnswer(last).split(/(?<=\s)/);
    let i = 0;
    const timer = window.setInterval(() => {
      if (i < words.length) onEvent({ type: "delta", text: words[i++] });
      else {
        window.clearInterval(timer);
        onEvent({ type: "done" });
      }
    }, 28);
    return () => window.clearInterval(timer);
  }
  async copilotStatus(): Promise<CopilotStatus> {
    return { installed: true, path: "C:\\Users\\alex\\AppData\\Local\\Microsoft\\WinGet\\Links\\copilot.exe", version: "GitHub Copilot CLI 1.0.108.", auth: { source: "login", login: "alex", detail: "https://github.com" } };
  }
  async copilotLogin(onEvent: (event: LoginEvent) => void) {
    onEvent({ type: "line", text: "Requesting a device code from GitHub…" });
    await new Promise((r) => setTimeout(r, 700));
    onEvent({ type: "code", code: "8F2C-41DA", url: "https://github.com/login/device" });
    await new Promise((r) => setTimeout(r, 2500));
    onEvent({ type: "done", ok: true, message: "Signed in as alex" });
  }
  async copilotLoginCancel() {}
  async openGithub(url: string) {
    window.open(url, "_blank");
  }
}

function previewAnswer(prompt: string): string {
  const focus = /Focus app: (.+)/.exec(prompt)?.[1];
  return `**Preview mode** — this is a simulated answer. In the desktop app, your chosen provider writes it from the live data.

### What is going on
Memory is the bottleneck, not the processor: **13.3 GB of 16 GB** is in use and Windows is already compressing memory (about 600 MB) to cope.${
    focus ? `\n\nAbout **${focus}**: it is one of the larger consumers, but not the only one.` : ""
  }

### What to do, in order
1. **Shut down WSL/Docker when you are not using it** (\`wsl --shutdown\`) — frees ~3 GB at once.
2. **Close Chrome tabs you don't need**, or enable Memory Saver — 34 processes hold 2.6 GB.
3. **Quit and restart Teams** once a day — it slowly accumulates memory.

### Worth knowing
Microsoft Defender's activity is probably linked to your builds. Excluding your source folders needs IT approval — ask them rather than changing it yourself.`;
}

export const ai: AiService = isDesktop ? new TauriAi() : new PreviewAi();
