import { useEffect, useState } from "react";
import { ai, PROVIDERS, providerInfo, type AiSettings, type AiSettingsView, type CopilotAuth, type CopilotStatus, type ProviderKind } from "../lib/ai";
import { isDesktop } from "../lib/backend";
import { assistantInfo } from "../lib/bridge";
import { getT, useT } from "../i18n";

interface Props {
  view: AiSettingsView;
  onChange: (view: AiSettingsView) => void;
  /** Shows a Done button (when the form is shown inline). */
  onDone?: () => void;
}

export function AiSettingsForm({ view, onChange, onDone }: Props) {
  const all = useT();
  const t = all.ai.settings;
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
      setStatus({ tone: "ok", text: value.trim() ? t.keySavedStatus : t.keyRemovedStatus });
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
      setStatus({ tone: "ok", text: t.modelsAvailable(list.length) });
    } catch (e) {
      setStatus({ tone: "error", text: String(e) });
    } finally {
      setLoading(false);
    }
  };

  const vault = navigator.userAgent.includes("Windows")
    ? t.vaultWindows
    : navigator.userAgent.includes("Mac")
      ? t.vaultMac
      : t.vaultOther;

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
        <span>{provider === "copilot" ? t.githubToken : t.apiKey} {!info.needsKey && <em>{t.optional}</em>}</span>
        <div className="field-row">
          <input
            type="password"
            placeholder={keys[provider] ? t.keySaved : t.pasteKey}
            value={keyDraft}
            onChange={(e) => setKeyDraft(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
          <button className="btn" disabled={!keyDraft.trim()} onClick={() => saveKey(keyDraft)}>{t.save}</button>
          {keys[provider] && <button className="btn ghost" onClick={() => saveKey("")}>{t.remove}</button>}
        </div>
        <small>{info.keyHint} {t.storedIn(vault)}</small>
      </label>

      {(provider === "openAi" || provider === "local") && (
        <label className="field">
          <span>{t.serverAddress}</span>
          <input
            value={provider === "local" ? settings.localBaseUrl : settings.openaiBaseUrl}
            onChange={(e) => update(provider === "local" ? { localBaseUrl: e.target.value } : { openaiBaseUrl: e.target.value })}
            spellCheck={false}
          />
          <small>
            {provider === "local"
              ? t.localServerHint
              : t.openAiServerHint}
          </small>
        </label>
      )}

      <label className="field">
        <span>{t.model}</span>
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
            {loading ? all.common.loading : t.loadModels}
          </button>
        </div>
      </label>

      <label className="toggle">
        <input type="checkbox" checked={settings.liveAnalysis} onChange={(e) => update({ liveAnalysis: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>{t.liveAnalysis}</strong>
          <small>{t.liveAnalysisHint}</small>
        </div>
      </label>

      {status && <p className={`status-line ${status.tone}`}>{status.text}</p>}

      <p className="privacy">
        {t.privacy}
        {!isDesktop && (!assistantInfo || assistantInfo.mock) && t.previewNothingSent}
      </p>

      {onDone && <button className="btn primary wide" onClick={onDone}>{all.common.done}</button>}
    </div>
  );
}

/** Copilot CLI detection and GitHub device-flow sign-in. */
function CopilotSetup() {
  const all = useT();
  const t = all.ai.copilot;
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
    setMessage(t.askingCode);
    try {
      await ai.copilotLogin((e) => {
        if (e.type === "code") {
          setCode({ code: e.code, url: e.url });
          setMessage(t.waitingApproval);
          navigator.clipboard.writeText(e.code).then(() => setCopied(true)).catch(() => {});
        } else if (e.type === "line") {
          setMessage(e.text);
        } else {
          // Sent as is by the Rust side (copilot.rs) when the user cancels.
          const cancelled = e.message === "Sign-in cancelled.";
          setPhase(e.ok ? "ok" : cancelled ? "idle" : "error");
          setMessage(e.ok || cancelled ? "" : e.message || t.notCompleted);
          setCode(null);
          refresh();
        }
      });
    } catch (err) {
      setPhase("error");
      setMessage(String(err));
    }
  };

  if (!status) return <p className="muted small">{t.looking}</p>;

  if (!status.installed) {
    return (
      <div className="copilot-card">
        <strong>{t.notInstalled}</strong>
        <p className="muted small">{t.installIntro}</p>
        <code className="cmd">winget install GitHub.Copilot</code>
        <p className="muted small">{t.orNode}<code>npm install -g @github/copilot</code></p>
        <button className="btn" onClick={() => ai.copilotStatus().then(setStatus)}>{t.checkAgain}</button>
      </div>
    );
  }

  return (
    <div className="copilot-card">
      <div className="copilot-head">
        <div>
          <strong>{status.version ?? t.defaultName}</strong>
          <p className="muted small">{t.subscription}</p>
        </div>
        {phase === "waiting" ? (
          <button className="btn" onClick={() => ai.copilotLoginCancel()}>{all.common.cancel}</button>
        ) : status.auth ? (
          <button className="btn" onClick={signIn} title={t.switchAccountTitle}>{t.switchAccount}</button>
        ) : (
          <button className="btn primary" onClick={signIn}>{t.signIn}</button>
        )}
      </div>
      {phase !== "waiting" && (
        <p className={`small status-line ${status.auth ? "ok" : ""}`}>
          {status.auth ? `✓ ${describeAuth(status.auth)}` : t.notSignedIn}
        </p>
      )}
      {code && phase === "waiting" && (
        <div className="device-code">
          <p className="small muted">{t.steps}</p>
          <div className="device-row">
            <span className="code">{code.code}</span>
            <button
              className="btn"
              onClick={() => navigator.clipboard.writeText(code.code).then(() => setCopied(true))}
            >
              {copied ? t.copied : t.copyCode}
            </button>
            <button className="btn primary" onClick={() => ai.openGithub(code.url)}>{t.openGithub}</button>
          </div>
        </div>
      )}
      {message && <p className={`small status-line ${phase === "error" ? "error" : phase === "ok" ? "ok" : ""}`}>{message}</p>}
      <p className="muted small">
        {t.safety}
      </p>
    </div>
  );
}

function describeAuth(auth: CopilotAuth): string {
  const t = getT().ai.copilot;
  const host = auth.detail && auth.detail !== "https://github.com" ? ` (${auth.detail.replace(/^https:\/\//, "")})` : "";
  switch (auth.source) {
    case "login":
      return auth.login ? t.signedInAs(auth.login, host) : t.signedIn;
    case "gh":
      return t.usingGh(auth.login);
    case "env":
      // "token saved in Vigil" is a marker from the Rust side, not a visible text.
      return auth.detail === "token saved in Vigil" ? t.usingSavedToken : t.usingVariable(auth.detail ?? "");
  }
}
