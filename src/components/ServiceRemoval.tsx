// Removing a Windows service from the Services view: uninstall its program,
// or delete the service itself, with a strong confirmation. Every rule is
// enforced in Rust (vigil-core/src/service_removal.rs); this only explains.

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { intlTag, useT } from "../i18n";
import { servicesApi, type RemovalInfo, type ServiceBackup, type ServiceRow } from "../lib/services";
import "./removal.css";

interface PanelProps {
  service: ServiceRow;
  /** Bumped by the parent after any change, to re-check. */
  version: number;
  onDisable: () => void;
  onRelaunch: () => void;
  onDone: (ok: boolean, text: string) => void;
}

/**
 * The "Remove" part of a service's detail. It asks Vigil's engine what is
 * allowed (and why not) only when the panel is opened.
 *
 * React tip: the effect's cleanup flips `live`, so an answer arriving after the
 * panel closed (or another service was opened) is simply ignored.
 */
export function RemovalPanel({ service, version, onDisable, onRelaunch, onDone }: PanelProps) {
  const t = useT().services;
  const r = t.removal;
  const [info, setInfo] = useState<RemovalInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [dialog, setDialog] = useState(false);

  useEffect(() => {
    let live = true;
    setInfo(null);
    setError(null);
    servicesApi
      .removalInfo(service.name)
      .then((i) => live && setInfo(i))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [service.name, version]);

  if (error) return null;
  if (!info) return <p className="muted small removal-checking">{r.checking}</p>;

  return (
    <section className={`removal ${info.plan === "refused" ? "refused" : ""}`}>
      <span className="footer-label">{r.title}</span>
      {info.plan === "refused" ? (
        <p className="removal-refused">
          <span aria-hidden>🔒</span>
          <span>
            <strong>{r.refused}</strong> — {info.refusal}
          </span>
        </p>
      ) : (
        <>
          <p className="muted small">
            {info.plan === "uninstall"
              ? r.uninstallText(info.program ?? service.displayName, info.publisher)
              : info.orphan
                ? info.binary
                  ? r.orphanText(info.binary)
                  : r.orphanNoPath
                : r.deleteText}
          </p>
          <div className="removal-actions">
            {info.plan === "delete" && !info.orphan && service.startType !== "disabled" && (
              <button className="btn" onClick={onDisable}>
                {r.disableInstead}
              </button>
            )}
            <button className="btn danger-ghost" disabled={!info.elevated} onClick={() => setDialog(true)}>
              {info.plan === "uninstall" ? r.uninstall(info.program ?? service.displayName) : r.delete}
            </button>
            {!info.elevated && (
              <span className="muted small">
                {r.needsAdmin}{" "}
                <button className="link small" onClick={onRelaunch}>
                  {t.restartAsAdmin}
                </button>
              </span>
            )}
          </div>
        </>
      )}
      <AnimatePresence>
        {dialog && (
          <RemoveDialog
            service={service}
            info={info}
            onClose={() => setDialog(false)}
            onDisable={() => {
              setDialog(false);
              onDisable();
            }}
            onDone={(ok, text) => {
              setDialog(false);
              onDone(ok, text);
            }}
          />
        )}
      </AnimatePresence>
    </section>
  );
}

function RemoveDialog({
  service,
  info,
  onClose,
  onDisable,
  onDone,
}: {
  service: ServiceRow;
  info: RemovalInfo;
  onClose: () => void;
  onDisable: () => void;
  onDone: (ok: boolean, text: string) => void;
}) {
  const all = useT();
  const t = all.services;
  const d = t.removeDialog;
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const uninstall = info.plan === "uninstall";
  const ready = !info.typedConfirmation || typed.trim().toLowerCase() === info.name.toLowerCase();

  const signature =
    info.signState === "signed" && info.signer
      ? d.signedBy(info.signer)
      : info.signState === "unsigned"
        ? d.unsigned
        : info.signState === "invalid"
          ? d.invalid
          : d.unknown;

  const go = async () => {
    setBusy(true);
    try {
      const text = uninstall ? await servicesApi.uninstall(service) : (await servicesApi.remove(service, typed)).message;
      onDone(true, text);
    } catch (e) {
      onDone(false, String(e));
    }
  };

  return (
    <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={onClose}>
      <motion.div
        className="modal removal-dialog"
        role="alertdialog"
        aria-modal
        initial={{ scale: 0.96, y: 10 }}
        animate={{ scale: 1, y: 0 }}
        exit={{ scale: 0.96, y: 10 }}
        onClick={(e) => e.stopPropagation()}
      >
        <h2>{uninstall ? d.uninstallTitle(info.program ?? service.displayName) : d.deleteTitle(service.displayName)}</h2>

        <span className="footer-label">{d.what}</span>
        <dl className="facts removal-facts">
          <div>
            <dt>{t.facts.name}</dt>
            <dd className="mono">{info.name}</dd>
          </div>
          {info.publisher && (
            <div>
              <dt>{d.publisher}</dt>
              <dd>{info.publisher}</dd>
            </div>
          )}
          <div>
            <dt>{d.signature}</dt>
            <dd>{info.binaryExists ? signature : "—"}</dd>
          </div>
          <div>
            <dt>{d.state}</dt>
            <dd>
              {info.running ? d.running : d.stopped} · {t.start[service.startType]}
            </dd>
          </div>
          <div className="wide">
            <dt>{d.program}</dt>
            <dd className="mono">
              {info.binary ?? "—"}
              {!info.binaryExists && <span className="removal-missing">{d.missing}</span>}
            </dd>
          </div>
        </dl>
        {(info.description || service.description) && <p className="muted small">{info.description || service.description}</p>}

        {!uninstall && !info.orphan && service.startType !== "disabled" && (
          <div className="removal-safer">
            <div>
              <strong>{d.saferTitle}</strong>
              <span>{d.saferBody}</span>
            </div>
            <button className="btn" onClick={onDisable}>
              {t.removal.disableInstead}
            </button>
          </div>
        )}

        <span className="footer-label">{d.consequences}</span>
        <p className="small">
          {uninstall ? d.uninstallBody(info.program ?? service.displayName) : info.orphan ? d.deleteOrphan : d.deleteFull}
        </p>
        {!uninstall && <p className="muted small">{d.backup}</p>}

        {info.typedConfirmation && (
          <label className="removal-type">
            <span className="small">{d.typeToConfirm(info.name)}</span>
            <input
              className="mono"
              value={typed}
              autoFocus
              spellCheck={false}
              autoComplete="off"
              onChange={(e) => setTyped(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && ready && !busy && go()}
            />
          </label>
        )}

        <div className="modal-actions">
          <button className="btn ghost" onClick={onClose}>
            {all.common.cancel}
          </button>
          <button className="btn danger" disabled={!ready || busy} onClick={go}>
            {busy ? t.working : uninstall ? d.confirmUninstall : d.confirmDelete}
          </button>
        </div>
      </motion.div>
    </motion.div>
  );
}

/** Services Vigil deleted, with Restore (when the program is still there) and Forget. */
export function DeletedServices({
  version,
  elevated,
  onChanged,
}: {
  version: number;
  elevated: boolean;
  onChanged: (ok: boolean, text: string) => void;
}) {
  const t = useT().services.deleted;
  const [list, setList] = useState<ServiceBackup[]>([]);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    servicesApi
      .backups()
      .then((l) => live && setList(l))
      .catch(() => live && setList([]));
    return () => {
      live = false;
    };
  }, [version]);

  if (list.length === 0) return null;

  const run = async (id: string, action: () => Promise<string | void>) => {
    setBusy(id);
    try {
      const text = await action();
      onChanged(true, text ?? "");
    } catch (e) {
      onChanged(false, String(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="card deleted-services">
      <header className="card-head">
        <h2>{t.title}</h2>
      </header>
      <p className="muted small">{t.hint}</p>
      <ul>
        <AnimatePresence initial={false}>
          {list.map((b) => {
            const reason = !b.binaryExists ? t.gone : !elevated ? t.needsAdmin : null;
            return (
              <motion.li key={b.id} layout="position" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }}>
                <div className="deleted-main">
                  <strong>{b.displayName}</strong>
                  <span className="muted small mono">{b.name}</span>
                  <span className="muted small">
                    {t.when(new Date(b.deletedMs).toLocaleDateString(intlTag(), { day: "numeric", month: "long", year: "numeric" }))}
                    {b.pendingReboot && ` · ${t.pending}`}
                  </span>
                  {reason && <span className="small deleted-reason">{reason}</span>}
                </div>
                <div className="deleted-actions">
                  <button className="btn" disabled={!!reason || busy === b.id} onClick={() => run(b.id, () => servicesApi.restore(b.id))}>
                    {t.restore}
                  </button>
                  <button className="btn ghost" disabled={busy === b.id} onClick={() => run(b.id, () => servicesApi.forgetBackup(b.id))}>
                    {t.forget}
                  </button>
                </div>
              </motion.li>
            );
          })}
        </AnimatePresence>
      </ul>
    </section>
  );
}
