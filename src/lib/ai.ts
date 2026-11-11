// Bridge to the Rust AI commands (src-tauri/src/ai). In browser preview mode a
// simulated assistant streams a canned answer so the UI can be worked on freely.

import { Channel, invoke } from "@tauri-apps/api/core";
import { getT } from "../i18n";
import { isDesktop } from "./backend";
import { bridge, isAssistant } from "./bridge";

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

/** Provider texts come from the `ai` catalog through getters, so they follow the current language. */
const provider = (id: ProviderKind, name: string, needsKey: boolean): ProviderInfo => ({
  id,
  get name() {
    return id === "local" ? getT().ai.providers.local.name : name;
  },
  get vendor() {
    return getT().ai.providers[id].vendor;
  },
  needsKey,
  get keyHint() {
    return getT().ai.providers[id].keyHint;
  },
  get modelHint() {
    return getT().ai.providers[id].modelHint;
  },
});

export const PROVIDERS: ProviderInfo[] = [
  provider("anthropic", "Claude", true),
  provider("openAi", "OpenAI", true),
  provider("gemini", "Gemini", true),
  provider("copilot", "Copilot", false),
  provider("local", "Local", false),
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

/** The native version's assistant window: the same commands, over wry's IPC. */
class BridgeAi implements AiService {
  getSettings() {
    return bridge().call<AiSettingsView>("ai_get_settings");
  }
  saveSettings(settings: AiSettings) {
    return bridge().call<void>("ai_save_settings", { settings });
  }
  setApiKey(provider: ProviderKind, key: string) {
    return bridge().call<void>("ai_set_api_key", { provider, key });
  }
  listModels(provider: ProviderKind) {
    return bridge().call<string[]>("ai_list_models", { provider });
  }
  chat(request: ChatRequest, onEvent: (event: ChatEvent) => void) {
    const b = bridge();
    const channel = b.channel((m) => {
      const e = m as ChatEvent;
      onEvent(e);
      if (e.type === "done" || e.type === "error") b.closeChannel(channel);
    });
    b.call("ai_chat", { request, channel }).catch((e) => onEvent({ type: "error", message: String(e) }));
    return () => {
      b.closeChannel(channel);
      void b.call("ai_cancel", { requestId: request.requestId });
    };
  }
  copilotStatus() {
    return bridge().call<CopilotStatus>("copilot_status");
  }
  async copilotLogin(onEvent: (event: LoginEvent) => void) {
    const b = bridge();
    const channel = b.channel((m) => onEvent(m as LoginEvent));
    try {
      await b.call<void>("copilot_login", { channel });
    } finally {
      b.closeChannel(channel);
    }
  }
  copilotLoginCancel() {
    return bridge().call<void>("copilot_login_cancel");
  }
  openGithub(url: string) {
    return bridge().call<void>("open_github", { url });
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
    onEvent({ type: "line", text: getT().ai.preview.requestingCode });
    await new Promise((r) => setTimeout(r, 700));
    onEvent({ type: "code", code: "8F2C-41DA", url: "https://github.com/login/device" });
    await new Promise((r) => setTimeout(r, 2500));
    onEvent({ type: "done", ok: true, message: getT().ai.preview.signedInAs("alex") });
  }
  async copilotLoginCancel() {}
  async openGithub(url: string) {
    window.open(url, "_blank");
  }
}

function previewAnswer(prompt: string): string {
  // "Focus app:" is part of the data block, which stays in English (see aiContext.ts).
  const focus = /Focus app: (.+)/.exec(prompt)?.[1];
  return getT().ai.preview.answer(focus);
}

export const ai: AiService = isAssistant ? new BridgeAi() : isDesktop ? new TauriAi() : new PreviewAi();
