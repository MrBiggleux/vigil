// The native version's assistant window (vigil-assistant): the AI panel alone,
// in its own window and process, opened on demand. The native window sends
// the reports and the questions ("Ask AI about this app"…); the answers are
// streamed by Rust exactly as in the Tauri version.

import { StrictMode, useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { AnimatePresence, motion } from "motion/react";
import { AiPanel, type AiAsk } from "./components/AiPanel";
import { AiSettingsForm } from "./components/AiSettingsForm";
import type { View } from "./components/Sidebar";
import { ai, type AiSettingsView } from "./lib/ai";
import { assistantInfo, bridge } from "./lib/bridge";
import { applyNativeContext, applyNativeContexts } from "./lib/nativeContext";
import { pauseAnimationsWhenHidden } from "./lib/rest";
import { getT, i18n, useT } from "./i18n";
import "./styles.css";

/** A request from the native window (see vigil-assistant/src/protocol.rs). */
interface NativeAsk {
  view?: View;
  appKey?: string;
  serviceName?: string;
  question?: string;
  reason?: string;
  insight?: { title: string; detail: string };
}

/**
 * The palette follows the native window's theme, not only the system's: the
 * light palette lives in a `prefers-color-scheme: light` block, so it is
 * switched on or off by hand here.
 */
function applyTheme(theme: "dark" | "light") {
  for (const sheet of Array.from(document.styleSheets)) {
    let rules: CSSRuleList;
    try {
      rules = sheet.cssRules;
    } catch {
      continue;
    }
    for (let i = rules.length - 1; i >= 0; i--) {
      const rule = rules[i];
      if (rule instanceof CSSMediaRule && rule.conditionText.includes("prefers-color-scheme: light")) {
        if (theme === "light") {
          // Its rules, unconditional, at the same place.
          const inner = Array.from(rule.cssRules).map((r) => r.cssText);
          sheet.deleteRule(i);
          inner.reverse().forEach((css) => sheet.insertRule(css, i));
        } else {
          sheet.deleteRule(i);
        }
      }
    }
  }
  document.documentElement.style.colorScheme = theme;
}

function toAsk(a: NativeAsk): AiAsk {
  const question = a.insight ? getT().ai.explainInsight(a.insight.title, a.insight.detail) : a.question;
  return { nonce: Date.now(), appKey: a.appKey, serviceName: a.serviceName, question, reason: a.reason };
}

function AssistantApp() {
  const t = useT();
  const s = t.common.settingsDialog;
  const [view, setView] = useState<View>("overview");
  const [ask, setAsk] = useState<AiAsk | null>(null);
  const [settings, setSettings] = useState<AiSettingsView | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [hint, setHint] = useState<string | null>(null);

  const receive = useCallback((a: NativeAsk) => {
    if (a.view) setView(a.view);
    setAsk(toAsk(a));
  }, []);

  useEffect(() => {
    ai.getSettings().then(setSettings);
    const b = bridge();
    const offAsk = b.on("ask", (a) => receive(a as NativeAsk));
    const offSettings = b.on("settings", () => setSettingsOpen(true));
    const offView = b.on("view", (v) => setView(v as View));
    // The pages' data (Services, Storage, System info…) for the AI context.
    const offContext = b.on("context", (m) => {
      const { section, data } = m as { section: string; data: unknown };
      applyNativeContext(section, data);
    });
    // Start data: what the native window sent before this page was loaded.
    b.call<{ ask: NativeAsk | null; settings: boolean; context?: Record<string, unknown>; view?: View | null }>("assistant_init").then((init) => {
      applyNativeContexts(init.context);
      if (init.view) setView(init.view);
      if (init.ask) receive(init.ask);
      if (init.settings) setSettingsOpen(true);
    });
    return () => {
      offAsk();
      offSettings();
      offContext();
      offView();
    };
  }, [receive]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && settingsOpen) setSettingsOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [settingsOpen]);

  const openSettings = useCallback((h?: string) => {
    setHint(h ?? null);
    setSettingsOpen(true);
  }, []);
  const close = useCallback(() => void bridge().call("close"), []);
  const ignore = useCallback(() => {}, []);

  return (
    <div className="assistant-shell">
      <AiPanel open onClose={close} view={view} ask={ask} settings={settings} onOpenSettings={openSettings} onAnswerWhileClosed={ignore} />
      <AnimatePresence>
        {settingsOpen && (
          <motion.section
            className="assistant-settings"
            initial={{ opacity: 0, x: 24 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: 24 }}
            transition={{ duration: 0.18, ease: "easeOut" }}
          >
            <header className="ai-head">
              <div className="ai-title">
                <h2>{s.aiTitle}</h2>
              </div>
              <button className="btn" onClick={() => setSettingsOpen(false)}>
                {t.common.done}
              </button>
            </header>
            <div className="assistant-settings-body">
              <p className="muted small">{s.aiHint}</p>
              {hint && <p className="notice setup-hint">{hint}</p>}
              {settings ? <AiSettingsForm view={settings} onChange={setSettings} /> : <p className="muted small">…</p>}
            </div>
          </motion.section>
        )}
      </AnimatePresence>
    </div>
  );
}

applyTheme(assistantInfo?.theme ?? "dark");
pauseAnimationsWhenHidden();
i18n.init().finally(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <AssistantApp />
    </StrictMode>,
  ),
);
