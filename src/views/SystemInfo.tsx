import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import type { RequestAi } from "../App";
import { SearchIcon, SparkleIcon } from "../components/Icons";
import { getLocale, intlTag, useLocale, useT } from "../i18n";
import { num } from "../lib/format";
import { inventoryText, loadInventory, type Group, type Inventory, type Table } from "../lib/inventory";
import { loadHealth, onHealth, type HealthReport } from "../lib/health";
import { HealthCheck } from "../components/HealthCheck";

export function SystemInfo({ onAskAi }: { onAskAi: RequestAi }) {
  const all = useT();
  const t = all.system;
  const locale = useLocale();
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState("overview");
  const [query, setQuery] = useState("");
  const [showPrivate, setShowPrivate] = useState(false);
  const [copied, setCopied] = useState(false);
  const q = useDeferredValue(query.trim().toLowerCase());

  const load = (refresh: boolean) => {
    setLoading(true);
    setError(null);
    loadInventory(refresh)
      .then(setInventory)
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  };
  // Reloaded when the language changes, so the texts follow it.
  useEffect(() => load(false), [locale]);

  // The health check loads on its own: the verdict shows as soon as it's ready.
  const [health, setHealth] = useState<HealthReport | null>(null);
  const [healthBusy, setHealthBusy] = useState(true);
  const [healthError, setHealthError] = useState<string | null>(null);
  const checkHealth = (refresh: boolean) => {
    setHealthBusy(true);
    setHealthError(null);
    loadHealth(refresh)
      .then(setHealth)
      .catch((e) => setHealthError(String(e)))
      .finally(() => setHealthBusy(false));
  };
  useEffect(() => checkHealth(false), [locale]);
  useEffect(() => onHealth(setHealth), []);

  // A health card opens its inventory group and scrolls down to it.
  const details = useRef<HTMLHeadingElement>(null);
  const openGroup = (id: string) => {
    if (!groups.some((g) => g.id === id)) return;
    setQuery("");
    setSelected(id);
    requestAnimationFrame(() => details.current?.scrollIntoView({ behavior: "smooth", block: "start" }));
  };

  const groups = useMemo(() => inventory?.sections.flatMap((s) => s.groups) ?? [], [inventory]);
  const matches = useMemo(() => (q ? groups.map((g) => filterGroup(g, q)).filter((g): g is Group => g !== null) : []), [groups, q]);
  const current = groups.find((g) => g.id === selected) ?? groups[0];

  const copy = async () => {
    if (!inventory) return;
    await navigator.clipboard.writeText(inventoryText(inventory, showPrivate));
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{t.title}</h1>
          <p className="muted">
            {t.subtitle}
            {inventory && t.collectedIn(num(inventory.collectedMs / 1000, 1))}
          </p>
        </div>
        <div className="head-actions">
          <button className="btn ai-cta" onClick={() => onAskAi({})}>
            <SparkleIcon width={15} height={15} /> {all.common.askAi}
          </button>
          <button className="btn" onClick={() => setShowPrivate((v) => !v)} title={t.privateTip}>
            {showPrivate ? t.hidePrivate : t.showPrivate}
          </button>
          <button className="btn" onClick={copy} disabled={!inventory}>{copied ? t.copied : t.copyReport}</button>
          <button className="btn" onClick={() => load(true)} disabled={loading}>{loading ? t.collecting : t.refresh}</button>
        </div>
      </header>

      <HealthCheck report={health} loading={healthBusy} error={healthError} onRecheck={() => checkHealth(true)} onOpen={openGroup} />

      {error && <p className="notice error">{error}</p>}
      {!inventory && loading && (
        <div className="card empty-state">
          <div className="scan-spinner centered" />
          <p className="muted">{t.asking}</p>
        </div>
      )}

      {inventory && <h3 className="sysinfo-heading sysinfo-anchor" ref={details}>{t.health.inventory}</h3>}
      {inventory && (
        <div className="sysinfo">
          <aside className="card sysinfo-nav">
            <label className="search">
              <SearchIcon />
              <input placeholder={t.search} value={query} onChange={(e) => setQuery(e.target.value)} />
            </label>
            {inventory.sections.map((s) => (
              <div key={s.id} className="nav-section">
                <div className="nav-section-title">{s.title}</div>
                {s.groups.map((g) => (
                  <button
                    key={g.id}
                    className={`nav-group ${!q && current?.id === g.id ? "on" : ""}`}
                    onClick={() => {
                      setQuery("");
                      setSelected(g.id);
                    }}
                  >
                    <span className={`tone-dot tone-${g.tone}`} />
                    {g.title}
                  </button>
                ))}
              </div>
            ))}
          </aside>

          <div className="sysinfo-main">
            <AnimatePresence mode="wait">
              {q ? (
                <motion.div key="search" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} className="sysinfo-stack">
                  {matches.length === 0 && <p className="empty">{t.nothingMatches(query)}</p>}
                  {matches.map((g) => (
                    <GroupCard key={g.id} group={g} showPrivate={showPrivate} />
                  ))}
                </motion.div>
              ) : (
                current && (
                  <motion.div key={current.id} initial={{ opacity: 0, x: 8 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.18 }}>
                    <GroupCard group={current} showPrivate={showPrivate} />
                  </motion.div>
                )
              )}
            </AnimatePresence>
          </div>
        </div>
      )}
    </div>
  );
}

function GroupCard({ group, showPrivate }: { group: Group; showPrivate: boolean }) {
  const t = useT().system;
  return (
    <section className="card group-card">
      <h2>{group.title}</h2>
      {group.summary && <p className={`group-summary tone-${group.tone}`}>{group.summary}</p>}
      {group.fields.length > 0 && (
        <dl className="kv">
          {group.fields.map((f) => (
            <div key={f.label}>
              <dt>{f.label}</dt>
              <dd className={f.private && !showPrivate ? "blurred" : ""} title={f.private ? t.privateField : undefined}>
                {f.value}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {group.table && <SortableTable table={group.table} />}
    </section>
  );
}

function SortableTable({ table }: { table: Table }) {
  const t = useT().system;
  const [sort, setSort] = useState<{ col: number; desc: boolean } | null>(null);
  const rows = useMemo(() => {
    if (!sort) return table.rows;
    const sorted = [...table.rows].sort((a, b) => compare(a[sort.col], b[sort.col]));
    return sort.desc ? sorted.reverse() : sorted;
  }, [table.rows, sort]);

  return (
    <div className="info-table-wrap">
      <table className="info-table">
        <thead>
          <tr>
            {table.columns.map((c, i) => (
              <th key={c} onClick={() => setSort((s) => ({ col: i, desc: s?.col === i ? !s.desc : false }))}>
                {c}
                {sort?.col === i && <span className="sort-arrow">{sort.desc ? "↓" : "↑"}</span>}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              {r.map((cell, j) => (
                <td key={j} title={cell.length > 40 ? cell : undefined}>{cell}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted small">{t.rows(rows.length)}</p>
    </div>
  );
}

/** Sorts sizes ("1.2 GB", "1,2 Go") and numbers naturally, text alphabetically. */
function compare(a: string, b: string): number {
  const na = toNumber(a);
  const nb = toNumber(b);
  if (na !== null && nb !== null) return na - nb;
  return a.localeCompare(b, intlTag(), { numeric: true, sensitivity: "base" });
}

// English units and their French names (o, Ko, Mo, Go, To).
const UNITS: Record<string, number> = { B: 1, KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3, TB: 1024 ** 4, O: 1, KO: 1024, MO: 1024 ** 2, GO: 1024 ** 3, TO: 1024 ** 4 };
function toNumber(s: string): number | null {
  const m = /^([\d.,\s\u00a0\u202f]+?)\s*(B|KB|MB|GB|TB|o|Ko|Mo|Go|To)?$/i.exec(s.trim());
  if (!m) return null;
  // French: "1 234,5" (spaces group thousands, comma for decimals); English: "1,234.5".
  const digits = getLocale() === "fr" ? m[1].replace(/[\s\u00a0\u202f]/g, "").replace(",", ".") : m[1].replace(/[,\s]/g, "");
  const n = parseFloat(digits);
  if (Number.isNaN(n)) return null;
  return n * (m[2] ? UNITS[m[2].toUpperCase()] : 1);
}

/** Keeps only what matches the search; null when nothing does. */
function filterGroup(g: Group, q: string): Group | null {
  if (g.title.toLowerCase().includes(q)) return g;
  const fields = g.fields.filter((f) => `${f.label} ${f.value}`.toLowerCase().includes(q));
  const rows = g.table?.rows.filter((r) => r.join(" ").toLowerCase().includes(q)) ?? [];
  if (fields.length === 0 && rows.length === 0) return null;
  return { ...g, fields, table: g.table && rows.length ? { ...g.table, rows } : null };
}
