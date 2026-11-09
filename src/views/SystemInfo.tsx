import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useEffect, useMemo, useState } from "react";
import type { RequestAi } from "../App";
import { SearchIcon, SparkleIcon } from "../components/Icons";
import { inventoryText, loadInventory, type Group, type Inventory, type Table } from "../lib/inventory";

export function SystemInfo({ onAskAi }: { onAskAi: RequestAi }) {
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
  useEffect(() => load(false), []);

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
          <h1>System info</h1>
          <p className="muted">
            What is inside this computer and what runs on it, with a word of explanation where it matters.
            {inventory && ` Collected in ${(inventory.collectedMs / 1000).toFixed(1)} s.`}
          </p>
        </div>
        <div className="head-actions">
          <button className="btn ai-cta" onClick={() => onAskAi({})}>
            <SparkleIcon width={15} height={15} /> Ask AI
          </button>
          <button className="btn" onClick={() => setShowPrivate((v) => !v)} title="Serial numbers, domain, computer name">
            {showPrivate ? "Hide private" : "Show private"}
          </button>
          <button className="btn" onClick={copy} disabled={!inventory}>{copied ? "Copied ✓" : "Copy report"}</button>
          <button className="btn" onClick={() => load(true)} disabled={loading}>{loading ? "Collecting…" : "Refresh"}</button>
        </div>
      </header>

      {error && <p className="notice error">{error}</p>}
      {!inventory && loading && (
        <div className="card empty-state">
          <div className="scan-spinner centered" />
          <p className="muted">Asking Windows about its hardware and software…</p>
        </div>
      )}

      {inventory && (
        <div className="sysinfo">
          <aside className="card sysinfo-nav">
            <label className="search">
              <SearchIcon />
              <input placeholder="Search everything…" value={query} onChange={(e) => setQuery(e.target.value)} />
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
                  {matches.length === 0 && <p className="empty">Nothing matches “{query}”.</p>}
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
  return (
    <section className="card group-card">
      <h2>{group.title}</h2>
      {group.summary && <p className={`group-summary tone-${group.tone}`}>{group.summary}</p>}
      {group.fields.length > 0 && (
        <dl className="kv">
          {group.fields.map((f) => (
            <div key={f.label}>
              <dt>{f.label}</dt>
              <dd className={f.private && !showPrivate ? "blurred" : ""} title={f.private ? "Private: never sent to the AI" : undefined}>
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
      <p className="muted small">{rows.length} {rows.length === 1 ? "row" : "rows"}</p>
    </div>
  );
}

/** Sorts sizes ("1.2 GB") and numbers naturally, text alphabetically. */
function compare(a: string, b: string): number {
  const na = toNumber(a);
  const nb = toNumber(b);
  if (na !== null && nb !== null) return na - nb;
  return a.localeCompare(b, "en", { numeric: true, sensitivity: "base" });
}

const UNITS: Record<string, number> = { B: 1, KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3, TB: 1024 ** 4 };
function toNumber(s: string): number | null {
  const m = /^([\d.,]+)\s*(B|KB|MB|GB|TB)?$/i.exec(s.trim());
  if (!m) return null;
  return parseFloat(m[1].replace(",", "")) * (m[2] ? UNITS[m[2].toUpperCase()] : 1);
}

/** Keeps only what matches the search; null when nothing does. */
function filterGroup(g: Group, q: string): Group | null {
  if (g.title.toLowerCase().includes(q)) return g;
  const fields = g.fields.filter((f) => `${f.label} ${f.value}`.toLowerCase().includes(q));
  const rows = g.table?.rows.filter((r) => r.join(" ").toLowerCase().includes(q)) ?? [];
  if (fields.length === 0 && rows.length === 0) return null;
  return { ...g, fields, table: g.table && rows.length ? { ...g.table, rows } : null };
}
