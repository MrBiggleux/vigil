import { AnimatePresence, motion } from "motion/react";
import { memo, useCallback, useEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import { live, useLiveValue } from "../hooks/useReport";
import { ai, providerInfo, type AiSettingsView, type ChatMessage } from "../lib/ai";
import { analyzeInstruction, buildContext, findService, suggestions, systemPrompt, type AiFocus } from "../lib/aiContext";
import { useT } from "../i18n";
import { SparkleIcon } from "./Icons";
import type { View } from "./Sidebar";

/** A request coming from elsewhere in the UI ("Ask AI about this app"…). */
export interface AiAsk {
  nonce: number;
  appKey?: string;
  /** A Windows service to present (its name, e.g. "wuauserv"). */
  serviceName?: string;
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
  view: View;
  ask: AiAsk | null;
  /** Loaded and saved by the app (the Settings dialog edits them). */
  settings: AiSettingsView | null;
  /** Opens Settings › AI assistant; `hint` explains why. */
  onOpenSettings: (hint?: string) => void;
  onAnswerWhileClosed: (answer: string) => void;
}

let counter = 0;
const newId = () => `${Date.now().toString(36)}-${(counter++).toString(36)}`;

export function AiPanel({ open, onClose, view, ask, settings, onOpenSettings, onAnswerWhileClosed }: Props) {
  const all = useT();
  const msg = all.ai.panel;
  const [turns, setTurns] = useState<Turn[]>([]);
  const [input, setInput] = useState("");
  const cancelRef = useRef<(() => void) | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  // React tip: refs hold the latest values without re-running effects —
  // handy for callbacks fired later (live analysis, external asks).
  // The live report is read from its store when a question is sent: the panel
  // doesn't need to re-render at every report.
  const hasReport = useLiveValue((r) => r !== null);
  const latest = useRef({ view, open, turns });
  latest.current = { view, open, turns };


  const busy = turns.some((t) => t.status === "streaming");
  const provider = settings?.settings.provider ?? "anthropic";
  const model = settings?.settings.models[provider] || (provider === "copilot" ? "auto" : "");
  const ready = !!settings && !!model && (settings.keys[provider] || !providerInfo(provider).needsKey);

  const send = useCallback(
    (display: string, instruction: string, focus: AiFocus) => {
      const { turns } = latest.current;
      const { report, history } = live.current;
      if (!report || !settings) return;
      if (!ready) {
        onOpenSettings(msg.setupFirst(providerInfo(settings.settings.provider).needsKey));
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
      // Tokens arrive dozens of times per second: apply them at most once per
      // frame, so the Markdown is re-rendered ~60 times/s at most, not per token.
      let pending = "";
      let frame = 0;
      const flush = () => {
        frame = 0;
        const text = pending;
        pending = "";
        if (text) patch((t) => ({ ...t, text: t.text + text }));
      };
      setTurns((prev) => [
        ...prev,
        { id: newId(), role: "user", text: display, context },
        { id: answerId, role: "assistant", text: "", status: "streaming", notices: [], model },
      ]);

      const patch = (fn: (t: Turn) => Turn) =>
        setTurns((prev) => prev.map((t) => (t.id === answerId ? fn(t) : t)));

      cancelRef.current = ai.chat(
        { requestId: answerId, provider, model, system: systemPrompt(), messages },
        (event) => {
          switch (event.type) {
            case "delta":
              answer += event.text;
              pending += event.text;
              if (!frame) frame = requestAnimationFrame(flush);
              break;
            case "notice":
              patch((t) => ({ ...t, notices: [...(t.notices ?? []), event.message] }));
              break;
            case "error":
              if (frame) cancelAnimationFrame(frame);
              flush();
              patch((t) => ({ ...t, status: "error", notices: [...(t.notices ?? []), event.message] }));
              break;
            case "done":
              if (frame) cancelAnimationFrame(frame);
              flush();
              patch((t) => ({ ...t, status: "done" }));
              if (!latest.current.open) onAnswerWhileClosed(answer);
              break;
          }
        },
      );
    },
    [settings, ready, provider, model, onAnswerWhileClosed, msg],
  );

  const stop = () => {
    cancelRef.current?.();
    setTurns((prev) => prev.map((t) => (t.status === "streaming" ? { ...t, status: "stopped" } : t)));
  };

  const analyze = (appKey?: string, serviceName?: string) => {
    const { view } = latest.current;
    const { report } = live.current;
    if (!report) return;
    const service = serviceName ? findService(serviceName) : undefined;
    if (service) {
      const focus: AiFocus = { view: "services", serviceName: service.name };
      send(msg.analyzeService(service.displayName), analyzeInstruction(focus, report), focus);
      return;
    }
    if (serviceName) {
      // The list hasn't reached this window: the name alone.
      send(msg.analyzeService(serviceName), all.ai.analyzeService(serviceName, serviceName), { view: "services" });
      return;
    }
    const focus: AiFocus = { view, appKey };
    const app = appKey ? report.apps.find((a) => a.key === appKey) : undefined;
    send(app ? msg.analyzeApp(app.displayName) : msg.analyzeView, analyzeInstruction(focus, report), focus);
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
      const { view } = latest.current;
      const { report } = live.current;
      if (report) send(msg.liveAnalysis(ask.reason), `${ask.reason} ${analyzeInstruction({ view }, report)}`, { view });
    } else analyze(ask.appKey, ask.serviceName);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ask?.nonce, settings]);

  // Keep the newest text in sight while streaming.
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [turns]);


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
                <h2>{msg.title}</h2>
                <button className="model-chip" onClick={() => onOpenSettings()}>
                  {providerInfo(provider).name} · {model || msg.chooseModel}
                </button>
              </div>
            </div>
            <div className="ai-head-actions">
              {turns.length > 0 && (
                <button className="icon-btn" title={msg.newConversation} onClick={() => { stop(); setTurns([]); }}>
                  ↺
                </button>
              )}
              <button className="icon-btn" title={msg.aiSettings} onClick={() => onOpenSettings()}>⚙</button>
              <button className="icon-btn" title={all.common.close} onClick={onClose}>✕</button>
            </div>
          </header>

          {
            <>
              <div className="ai-body" ref={scrollRef}>
                {turns.length === 0 ? (
                  <div className="ai-empty">
                    <div className="ai-empty-glow"><SparkleIcon width={28} height={28} /></div>
                    <h3>{msg.emptyTitle}</h3>
                    <p className="muted">
                      {msg.emptyText}
                    </p>
                    <button className="btn primary" onClick={() => analyze()} disabled={!hasReport}>
                      <SparkleIcon width={15} height={15} /> {msg.analyzeView}
                    </button>
                    {!ready && settings && (
                      <p className="small muted">{msg.pickFirst}<button className="link" onClick={() => onOpenSettings()}>{msg.pickFirstLink}</button>{msg.pickFirstEnd}</p>
                    )}
                    <div className="chips">
                      {suggestions(view).map((s) => (
                        <button key={s} className="chip" onClick={() => askQuestion(s)}>{s}</button>
                      ))}
                    </div>
                  </div>
                ) : (
                  turns.map((t) => <TurnView key={t.id} turn={t} />)
                )}
              </div>

              <footer className="ai-input">
                {turns.length > 0 && !busy && (
                  <div className="chips compact">
                    <button className="chip accent" onClick={() => analyze()}>
                      <SparkleIcon width={12} height={12} /> {msg.reanalyze}
                    </button>
                  </div>
                )}
                <div className="input-row">
                  <textarea
                    rows={2}
                    placeholder={msg.placeholder}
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
                    <button className="btn" onClick={stop}>{msg.stop}</button>
                  ) : (
                    <button className="btn primary" onClick={() => askQuestion(input)} disabled={!input.trim()}>{msg.send}</button>
                  )}
                </div>
              </footer>
            </>
          }
        </motion.aside>
      )}
    </AnimatePresence>
  );
}

/**
 * One turn of the conversation.
 *
 * React tip: while an answer streams, `turns` changes many times per second,
 * but every finished turn keeps the same object. memo() compares the props
 * by reference and skips those, so only the streaming answer re-parses its
 * Markdown instead of the whole conversation.
 */
const TurnView = memo(function TurnView({ turn: t }: { turn: Turn }) {
  const msg = useT().ai.panel;
  return t.role === "user" ? (
    <div className="turn-user">
      <p>{t.text}</p>
      {t.context && (
        <details className="data-sent">
          <summary>{msg.dataSent}</summary>
          <pre>{t.context}</pre>
        </details>
      )}
    </div>
  ) : (
    <motion.div className={`turn-ai ${t.status}`} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }}>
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
      {t.status === "stopped" && <p className="notice">{msg.stopped}</p>}
      {t.status !== "streaming" && <p className="turn-meta">{t.model}</p>}
    </motion.div>
  );
});
