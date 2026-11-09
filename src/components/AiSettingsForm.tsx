import { useState } from "react";
import { ai, PROVIDERS, providerInfo, type AiSettings, type AiSettingsView, type ProviderKind } from "../lib/ai";
import { isDesktop } from "../lib/backend";

interface Props {
  view: AiSettingsView;
  onChange: (view: AiSettingsView) => void;
  onDone: () => void;
}

export function AiSettingsForm({ view, onChange, onDone }: Props) {
  const { settings, keys } = view;
  const provider = settings.provider;
  const info = providerInfo(provider);
  const [keyDraft, setKeyDraft] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [status, setStatus] = useState<{ tone: "ok" | "error"; text: string } | null>(null);
  const [loading, setLoading] = useState(false);

  const update = (patch: Partial<AiSettings>) => {
    const next = { ...view, settings: { ...settings, ...patch } };
    onChange(next);
    ai.saveSettings(next.settings).catch((e) => setStatus({ tone: "error", text: String(e) }));
  };

  const selectProvider = (id: ProviderKind) => {
    setModels([]);
    setKeyDraft("");
    setStatus(null);
    update({ provider: id });
  };

  const saveKey = async (value: string) => {
    try {
      await ai.setApiKey(provider, value);
      onChange({ ...view, keys: { ...keys, [provider]: value.trim().length > 0 } });
      setKeyDraft("");
      setStatus({ tone: "ok", text: value.trim() ? "Key saved securely." : "Key removed." });
    } catch (e) {
      setStatus({ tone: "error", text: String(e) });
    }
  };

  const loadModels = async () => {
    setLoading(true);
    setStatus(null);
    try {
      const list = await ai.listModels(provider);
      setModels(list);
      setStatus({ tone: "ok", text: `${list.length} models available.` });
    } catch (e) {
      setStatus({ tone: "error", text: String(e) });
    } finally {
      setLoading(false);
    }
  };

  const vault = navigator.userAgent.includes("Windows")
    ? "Windows Credential Manager"
    : navigator.userAgent.includes("Mac")
      ? "macOS Keychain"
      : "the system keyring";

  return (
    <div className="ai-settings">
      <div className="provider-grid">
        {PROVIDERS.map((p) => (
          <button key={p.id} className={`provider-card ${p.id === provider ? "on" : ""}`} onClick={() => selectProvider(p.id)}>
            <strong>{p.name}</strong>
            <span>{p.vendor}</span>
            {(keys[p.id] || !p.needsKey) && <span className="provider-ready">●</span>}
          </button>
        ))}
      </div>

      <label className="field">
        <span>API key {!info.needsKey && <em>(optional)</em>}</span>
        <div className="field-row">
          <input
            type="password"
            placeholder={keys[provider] ? "•••••••• saved — type to replace" : "Paste your key"}
            value={keyDraft}
            onChange={(e) => setKeyDraft(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
          <button className="btn" disabled={!keyDraft.trim()} onClick={() => saveKey(keyDraft)}>Save</button>
          {keys[provider] && <button className="btn ghost" onClick={() => saveKey("")}>Remove</button>}
        </div>
        <small>{info.keyHint} Stored in {vault}, never in plain text.</small>
      </label>

      {(provider === "openAi" || provider === "local") && (
        <label className="field">
          <span>Server address</span>
          <input
            value={provider === "local" ? settings.localBaseUrl : settings.openaiBaseUrl}
            onChange={(e) => update(provider === "local" ? { localBaseUrl: e.target.value } : { openaiBaseUrl: e.target.value })}
            spellCheck={false}
          />
          <small>
            {provider === "local"
              ? "Ollama: http://localhost:11434/v1 · LM Studio: http://localhost:1234/v1"
              : "Change only for an OpenAI-compatible service (Azure, OpenRouter, a company gateway…)."}
          </small>
        </label>
      )}

      <label className="field">
        <span>Model</span>
        <div className="field-row">
          <input
            list="ai-models"
            placeholder={info.modelHint}
            value={settings.models[provider] ?? ""}
            onChange={(e) => update({ models: { ...settings.models, [provider]: e.target.value.trim() } })}
            spellCheck={false}
          />
          <datalist id="ai-models">
            {models.map((m) => (
              <option key={m} value={m} />
            ))}
          </datalist>
          <button className="btn" onClick={loadModels} disabled={loading}>
            {loading ? "Loading…" : "Load models"}
          </button>
        </div>
      </label>

      <label className="toggle">
        <input type="checkbox" checked={settings.liveAnalysis} onChange={(e) => update({ liveAnalysis: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>Live analysis</strong>
          <small>Automatically ask for an analysis when your PC's health gets worse (at most every 5 minutes).</small>
        </div>
      </label>

      {status && <p className={`status-line ${status.tone}`}>{status.text}</p>}

      <p className="privacy">
        🔒 Only a summary of measurements is sent: app names and resource figures. Your machine name, file paths and
        documents are never included. You can see the exact text under “Data sent” in each answer.
        {!isDesktop && " (Preview mode: nothing is actually sent.)"}
      </p>

      <button className="btn primary wide" onClick={onDone}>Done</button>
    </div>
  );
}
