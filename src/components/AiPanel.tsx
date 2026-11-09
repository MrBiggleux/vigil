import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import type { HistoryPoint } from "../hooks/useReport";
import { ai, providerInfo, type AiSettingsView, type ChatMessage } from "../lib/ai";
import { analyzeInstruction, buildContext, SUGGESTIONS, SYSTEM_PROMPT, type AiFocus } from "../lib/aiContext";
import type { Report } from "../lib/types";
import { AiSettingsForm } from "./AiSettingsForm";
import { SparkleIcon } from "./Icons";
import type { View } from "./Sidebar";

/** A request coming from elsewhere in the UI ("Ask AI about this app"…). */
export interface AiAsk {
  nonce: number;
  appKey?: string;
  question?: string;
  reason?: string;
}

interface Turn {
  id: string;
  role: "user" | "assistant";
  text: string;
  /** For user turns: the data block that was attached. */
  context?: string;
  status?: "streaming" | "done" | "stopped" | "error";
  notices?: string[];
  model?: string;
}

interface Props {
  open: boolean;
  onClose: () => void;
  report: Report | null;
  history: HistoryPoint[];
  view: View;
  ask: AiAsk | null;
  onSettingsChange: (view: AiSettingsView) => void;
  onAnswerWhileClosed: (answer: string) => void;
}

let counter = 0;
const newId = () => `${Date.now().toString(36)}-${(counter++).toString(36)}`;

export function AiPanel({ open, onClose, report, history, view, ask, onSettingsChange, onAnswerWhileClosed }: Props) {
  const [settings, setSettings] = useState<AiSettingsView | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [setupHint, setSetupHint] = useState(false);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [input, setInput] = useState("");
  const cancelRef = useRef<(() => void) | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  // React tip: refs hold the latest values without re-running effects —
  // handy for callbacks fired later (live analysis, external asks).
  const latest = useRef({ report, history, view, open, turns });
  latest.current = { report, history, view, open, turns };

  useEffect(() => {
    ai.getSettings().then((s) => {
      setSettings(s);
      onSettingsChange(s);
    });
  }, [onSettingsChange]);

  const busy = turns.some((t) => t.status === "streaming");
  const provider = settings?.settings.provider ?? "anthropic";
  const model = settings?.settings.models[provider] || (provider === "copilot" ? "auto" : "");
  const ready = !!settings && !!model && (settings.keys[provider] || !providerInfo(provider).needsKey);

  const send = useCallback(
    (display: string, instruction: string, focus: AiFocus) => {
      const { report, history, turns } = latest.current;
      if (!report || !settings) return;
      if (!ready) {
        setSetupHint(true);
        setShowSettings(true);
        return;
      }

      const context = buildContext(report, history, focus);
      // Earlier turns are replayed without their (now outdated) data blocks.
      const messages: ChatMessage[] = [];
      for (let i = 0; i + 1 < turns.length; i += 2) {
        const [q, a] = [turns[i], turns[i + 1]];
        if (a.text.trim()) {
          messages.push({ role: "user", content: q.text }, { role: "assistant", content: a.text });
        }
      }
      messages.push({ role: "user", content: `${instruction}\n\n<vigil_data>\n${context}\n</vigil_data>` });

      const answerId = newId();
      let answer = "";
      setTurns((prev) => [
        ...prev,
        { id: newId(), role: "user", text: display, context },
        { id: answerId, role: "assistant", text: "", status: "streaming", notices: [], model },
      ]);

      const patch = (fn: (t: Turn) => Turn) =>
        setTurns((prev) => prev.map((t) => (t.id === answerId ? fn(t) : t)));

      cancelRef.current = ai.chat(
        { requestId: answerId, provider, model, system: SYSTEM_PROMPT, messages },
        (event) => {
          switch (event.type) {
            case "delta":
              answer += event.text;
              patch((t) => ({ ...t, text: t.text + event.text }));
              break;
            case "notice":
              patch((t) => ({ ...t, notices: [...(t.notices ?? []), event.message] }));
              break;
            case "error":
              patch((t) => ({ ...t, status: "error", notices: [...(t.notices ?? []), event.message] }));
              break;
            case "done":
              patch((t) => ({ ...t, status: "done" }));
              if (!latest.current.open) onAnswerWhileClosed(answer);
              break;
          }
        },
      );
    },
    [settings, ready, provider, model, onAnswerWhileClosed],
  );

  const stop = () => {
    cancelRef.current?.();
    setTurns((prev) => prev.map((t) => (t.status === "streaming" ? { ...t, status: "stopped" } : t)));
  };

  const analyze = (appKey?: string) => {
    const { report, view } = latest.current;
    if (!report) return;
    const focus: AiFocus = { view, appKey };
    const app = appKey ? report.apps.find((a) => a.key === appKey) : undefined;
    send(app ? `Analyze ${app.displayName}` : `Analyze this view`, analyzeInstruction(focus, report), focus);
  };

  const askQuestion = (q: string) => {
    if (!q.trim()) return;
    send(q.trim(), q.trim(), { view: latest.current.view });
    setInput("");
  };

  // Requests from the rest of the app. Each one is handled exactly once.
  const handled = useRef(0);
  useEffect(() => {
    if (!ask || !settings || ask.nonce === handled.current) return;
    if (latest.current.turns.some((t) => t.status === "streaming")) return;
    handled.current = ask.nonce;
    if (ask.question) askQuestion(ask.question);
    else if (ask.reason) {
      const { report, view } = latest.current;
      if (report) send(`Live analysis — ${ask.reason}`, `${ask.reason} ${analyzeInstruction({ view }, report)}`, { view });
    } else analyze(ask.appKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ask?.nonce, settings]);

  // Keep the newest text in sight while streaming.
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [turns]);

  const updateSettings = (s: AiSettingsView) => {
    setSettings(s);
    onSettingsChange(s);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          className="ai-panel"
          initial={{ x: 40, opacity: 0 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: 40, opacity: 0 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
        >
          <header className="ai-head">
            <div className="ai-title">
              <SparkleIcon />
              <div>
                <h2>AI assistant</h2>
                <button className="model-chip" onClick={() => setShowSettings(true)}>
                  {providerInfo(provider).name} · {model || "choose a model"}
                </button>
              </div>
            </div>
            <div className="ai-head-actions">
              {turns.length > 0 && !showSettings && (
                <button className="icon-btn" title="New conversation" onClick={() => { stop(); setTurns([]); }}>
                  ↺
                </button>
              )}
              <button className="icon-btn" title="AI settings" onClick={() => setShowSettings((s) => !s)}>⚙</button>
              <button className="icon-btn" title="Close" onClick={onClose}>✕</button>
            </div>
          </header>

          {showSettings && settings ? (
            <div className="ai-body">
              {setupHint && (
                <p className="notice setup-hint">Choose a model{providerInfo(provider).needsKey ? " and save an API key" : ""} first, then ask again.</p>
              )}
              <AiSettingsForm
                view={settings}
                onChange={updateSettings}
                onDone={() => {
                  setShowSettings(false);
                  setSetupHint(false);
                }}
              />
            </div>
          ) : (
            <>
              <div className="ai-body" ref={scrollRef}>
                {turns.length === 0 ? (
                  <div className="ai-empty">
                    <div className="ai-empty-glow"><SparkleIcon width={28} height={28} /></div>
                    <h3>Get a second opinion</h3>
                    <p className="muted">
                      Your chosen AI reads the live numbers on this screen and explains what is going on, in plain words.
                    </p>
                    <button className="btn primary" onClick={() => analyze()} disabled={!report}>
                      <SparkleIcon width={15} height={15} /> Analyze this view
                    </button>
                    {!ready && settings && (
                      <p className="small muted">First, pick a provider and model in <button className="link" onClick={() => setShowSettings(true)}>settings</button>.</p>
                    )}
                    <div className="chips">
                      {SUGGESTIONS[view].map((s) => (
                        <button key={s} className="chip" onClick={() => askQuestion(s)}>{s}</button>
                      ))}
                    </div>
                  </div>
                ) : (
                  turns.map((t) =>
                    t.role === "user" ? (
                      <div key={t.id} className="turn-user">
                        <p>{t.text}</p>
                        {t.context && (
                          <details className="data-sent">
                            <summary>Data sent</summary>
                            <pre>{t.context}</pre>
                          </details>
                        )}
                      </div>
                    ) : (
                      <motion.div key={t.id} className={`turn-ai ${t.status}`} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }}>
                        {t.text ? (
                          <div className="md">
                            <Markdown>{t.text}</Markdown>
                          </div>
                        ) : (
                          t.status === "streaming" && (
                            <div className="thinking-dots"><span /><span /><span /></div>
                          )
                        )}
                        {t.status === "streaming" && t.text && <span className="caret" />}
                        {t.notices?.map((n) => (
                          <p key={n} className={`notice ${t.status === "error" ? "error" : ""}`}>{n}</p>
                        ))}
                        {t.status === "stopped" && <p className="notice">Stopped.</p>}
                        {t.status !== "streaming" && <p className="turn-meta">{t.model}</p>}
                      </motion.div>
                    ),
                  )
                )}
              </div>

              <footer className="ai-input">
                {turns.length > 0 && !busy && (
                  <div className="chips compact">
                    <button className="chip accent" onClick={() => analyze()}>
                      <SparkleIcon width={12} height={12} /> Re-analyze with fresh data
                    </button>
                  </div>
                )}
                <div className="input-row">
                  <textarea
                    rows={2}
                    placeholder="Ask about what you see…"
                    value={input}
                    onChange={(e) => setInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey) {
                        e.preventDefault();
                        if (!busy) askQuestion(input);
                      }
                    }}
                  />
                  {busy ? (
                    <button className="btn" onClick={stop}>Stop</button>
                  ) : (
                    <button className="btn primary" onClick={() => askQuestion(input)} disabled={!input.trim()}>Send</button>
                  )}
                </div>
              </footer>
            </>
          )}
        </motion.aside>
      )}
    </AnimatePresence>
  );
}
