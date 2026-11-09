import { useEffect, useState } from "react";
import { ai, PROVIDERS, providerInfo, type AiSettings, type AiSettingsView, type CopilotAuth, type CopilotStatus, type ProviderKind } from "../lib/ai";
import { isDesktop } from "../lib/backend";

interface Props {
  view: AiSettingsView;
  onChange: (view: AiSettingsView) => void;
  /** Shows a Done button (when the form is shown inline). */
  onDone?: () => void;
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

      {provider === "copilot" && <CopilotSetup />}

      <label className="field">
        <span>{provider === "copilot" ? "GitHub token" : "API key"} {!info.needsKey && <em>(optional)</em>}</span>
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

      {onDone && <button className="btn primary wide" onClick={onDone}>Done</button>}
    </div>
  );
}

/** Copilot CLI detection and GitHub device-flow sign-in. */
function CopilotSetup() {
  const [status, setStatus] = useState<CopilotStatus | null>(null);
  const [code, setCode] = useState<{ code: string; url: string } | null>(null);
  const [phase, setPhase] = useState<"idle" | "waiting" | "ok" | "error">("idle");
  const [message, setMessage] = useState("");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    ai.copilotStatus().then(setStatus).catch(() => setStatus({ installed: false, path: null, version: null, auth: null }));
  }, []);

  const refresh = () => ai.copilotStatus().then(setStatus).catch(() => {});

  const signIn = async () => {
    setPhase("waiting");
    setCode(null);
    setMessage("Asking GitHub for a sign-in code…");
    try {
      await ai.copilotLogin((e) => {
        if (e.type === "code") {
          setCode({ code: e.code, url: e.url });
          setMessage("Waiting for you to approve on GitHub…");
          navigator.clipboard.writeText(e.code).then(() => setCopied(true)).catch(() => {});
        } else if (e.type === "line") {
          setMessage(e.text);
        } else {
          const cancelled = e.message === "Sign-in cancelled.";
          setPhase(e.ok ? "ok" : cancelled ? "idle" : "error");
          setMessage(e.ok || cancelled ? "" : e.message || "Sign-in did not complete.");
          setCode(null);
          refresh();
        }
      });
    } catch (err) {
      setPhase("error");
      setMessage(String(err));
    }
  };

  if (!status) return <p className="muted small">Looking for GitHub Copilot CLI…</p>;

  if (!status.installed) {
    return (
      <div className="copilot-card">
        <strong>GitHub Copilot CLI is not installed</strong>
        <p className="muted small">Vigil talks to Copilot through GitHub's official command-line tool. Install it once, then come back here:</p>
        <code className="cmd">winget install GitHub.Copilot</code>
        <p className="muted small">or, with Node.js: <code>npm install -g @github/copilot</code></p>
        <button className="btn" onClick={() => ai.copilotStatus().then(setStatus)}>Check again</button>
      </div>
    );
  }

  return (
    <div className="copilot-card">
      <div className="copilot-head">
        <div>
          <strong>{status.version ?? "GitHub Copilot CLI"}</strong>
          <p className="muted small">Needs a GitHub Copilot subscription (Free, Pro, Business or Enterprise).</p>
        </div>
        {phase === "waiting" ? (
          <button className="btn" onClick={() => ai.copilotLoginCancel()}>Cancel</button>
        ) : status.auth ? (
          <button className="btn" onClick={signIn} title="Sign in with another GitHub account">Switch account</button>
        ) : (
          <button className="btn primary" onClick={signIn}>Sign in with GitHub</button>
        )}
      </div>
      {phase !== "waiting" && (
        <p className={`small status-line ${status.auth ? "ok" : ""}`}>
          {status.auth ? `✓ ${describeAuth(status.auth)}` : "Not signed in yet."}
        </p>
      )}
      {code && phase === "waiting" && (
        <div className="device-code">
          <p className="small muted">1. Open GitHub's device page · 2. Enter this code · 3. Approve</p>
          <div className="device-row">
            <span className="code">{code.code}</span>
            <button
              className="btn"
              onClick={() => navigator.clipboard.writeText(code.code).then(() => setCopied(true))}
            >
              {copied ? "Copied ✓" : "Copy code"}
            </button>
            <button className="btn primary" onClick={() => ai.openGithub(code.url)}>Open GitHub</button>
          </div>
        </div>
      )}
      {message && <p className={`small status-line ${phase === "error" ? "error" : phase === "ok" ? "ok" : ""}`}>{message}</p>}
      <p className="muted small">
        Copilot answers from the data Vigil sends, in an empty folder, with no permission to run tools or touch your
        files. Your GitHub sign-in is kept by the Copilot CLI in the system credential store.
      </p>
    </div>
  );
}

function describeAuth(auth: CopilotAuth): string {
  const host = auth.detail && auth.detail !== "https://github.com" ? ` (${auth.detail.replace(/^https:\/\//, "")})` : "";
  switch (auth.source) {
    case "login":
      return auth.login ? `Signed in as ${auth.login}${host}` : "Signed in with GitHub";
    case "gh":
      return `Using GitHub CLI's sign-in${auth.login ? ` (${auth.login})` : ""}`;
    case "env":
      return auth.detail === "token saved in Vigil" ? "Using the GitHub token saved below" : `Using the ${auth.detail} variable`;
  }
}
