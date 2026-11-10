import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { intlTag, useT } from "../i18n";
import { identityApi, useIdentitySettings, type AppIdentity } from "../lib/identity";
import { softwareApi } from "../lib/software";
import "./identity.css";

/**
 * What an app is: its file's own details, its signature, where it lives, and
 * a plain sentence — plus, on request, a description from Wikipedia.
 *
 * React tip: the effect depends on `appKey` only. When the user opens another
 * app, the cleanup flips `live` so a slow answer for the previous app can't
 * overwrite the new card (a classic race with async effects).
 */
export function IdentityCard({ appKey }: { appKey: string }) {
  const t = useT().identity;
  const settings = useIdentitySettings();
  const [card, setCard] = useState<AppIdentity | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<"online" | "package" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let live = true;
    setLoading(true);
    setCard(null);
    setError(null);
    (async () => {
      let c = await identityApi.card(appKey).catch(() => null);
      if (!live) return;
      setCard(c);
      setLoading(false);
      // The package manager's description: asked once, only when Vigil has none.
      if (c?.package && !c.packageChecked && !c.catalog) {
        setBusy("package");
        c = (await identityApi.packageDescription(appKey).catch(() => null)) ?? c;
        if (!live) return;
        setCard(c);
        setBusy(null);
      }
      // Online, automatically, only if allowed and nothing else describes it.
      if (settings.onlineAuto && c && !c.catalog && !c.packageDescription && !c.online && c.onlineQuery) {
        setBusy("online");
        c = (await identityApi.online(appKey).catch((e) => (setError(String(e)), null))) ?? c;
        if (!live) return;
        setCard(c);
        setBusy(null);
      }
    })();
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- re-run per app, not per setting change
  }, [appKey]);

  const lookOnline = async () => {
    setBusy("online");
    setError(null);
    try {
      const c = await identityApi.online(appKey, !!card?.online);
      if (c) setCard(c);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const askPackage = async () => {
    setBusy("package");
    try {
      const c = await identityApi.packageDescription(appKey);
      if (c) setCard(c);
    } finally {
      setBusy(null);
    }
  };

  if (loading) {
    return (
      <section className="id-card" aria-busy>
        <div className="id-skeleton wide" />
        <div className="id-skeleton" />
        <div className="id-skeleton short" />
      </section>
    );
  }
  if (!card) return null;

  const f = card.facts;
  const sign = f?.signature;
  const signText = !sign
    ? null
    : sign.state === "signed"
      ? sign.signer
        ? (sign.catalog ? t.sign.signedCatalog : t.sign.signed)(sign.signer)
        : t.sign.signedNoName
      : t.sign[sign.state];
  const date = (ms: number) => new Date(ms).toLocaleDateString(intlTag(), { day: "numeric", month: "long", year: "numeric" });
  const online = card.online;
  const manager = card.package?.manager ?? "winget";

  return (
    <motion.section className="id-card" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.18 }}>
      <header className="id-head">
        <h4>{t.title}</h4>
        {card.caution && <span className="id-pill">{t.caution.pill}</span>}
      </header>

      <p className="id-synthesis">{card.synthesis}</p>

      {card.caution && (
        <div className="id-caution">
          <strong>{t.caution.title}</strong>
          <p>{card.caution.reason}</p>
          <p className="muted small">{card.caution.advice}</p>
        </div>
      )}

      {f ? (
        <dl className="id-fields">
          {(f.version.company ?? f.installed?.publisher) && (
            <div><dt>{t.fields.publisher}</dt><dd>{f.version.company ?? f.installed?.publisher}</dd></div>
          )}
          {f.version.product && <div><dt>{t.fields.product}</dt><dd>{f.version.product}</dd></div>}
          {f.version.version && <div><dt>{t.fields.version}</dt><dd className="mono">{f.version.version}</dd></div>}
          {signText && (
            <div>
              <dt>{t.fields.signature}</dt>
              <dd className={`id-sign ${sign?.state}`}>{signText}</dd>
            </div>
          )}
          <div>
            <dt>{t.fields.location}</dt>
            <dd>
              <button
                className="id-path"
                title={`${f.path}\n\n${t.copyPath}`}
                onClick={() => {
                  navigator.clipboard.writeText(f.path);
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                }}
              >
                {copied ? t.copied : t.locations[f.location]}
              </button>
            </dd>
          </div>
          {f.installed && <div><dt>{t.fields.installedAs}</dt><dd>{f.installed.name}</dd></div>}
        </dl>
      ) : (
        <p className="muted small">{t.noExe}</p>
      )}

      {card.packageDescription && card.catalog && (
        <p className="id-package muted small">
          {t.pkg.from(manager, card.packageDescription)}
        </p>
      )}

      <AnimatePresence initial={false}>
        {online && (
          <motion.blockquote className="id-online" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
            {online.found ? (
              <>
                <p>{online.extract ?? online.description}</p>
                <footer>
                  <span>{t.online.source(online.source ?? "Wikidata", date(online.fetchedMs))}</span>
                  {online.url && (
                    <button className="link small" onClick={() => softwareApi.openUrl(online.url!)}>
                      {t.online.open} ↗
                    </button>
                  )}
                </footer>
              </>
            ) : (
              <p className="muted small">{t.online.none(online.query)}</p>
            )}
          </motion.blockquote>
        )}
      </AnimatePresence>

      <div className="id-actions">
        {card.onlineQuery && (
          <button className="btn small-btn" disabled={busy !== null} onClick={lookOnline}>
            {busy === "online" ? t.online.searching : online ? t.online.again : t.online.button}
          </button>
        )}
        {card.package && !card.packageChecked && card.catalog && (
          <button className="btn small-btn ghost" disabled={busy !== null} onClick={askPackage}>
            {busy === "package" ? t.pkg.loading(manager) : t.pkg.button(manager)}
          </button>
        )}
        {busy === "package" && !card.catalog && <span className="muted small">{t.pkg.loading(manager)}</span>}
        {card.package && card.packageChecked && !card.packageDescription && <span className="muted small">{t.pkg.none(manager)}</span>}
        {card.onlineQuery && <span className="muted small id-privacy">{t.online.privacy}</span>}
      </div>
      {error && <p className="notice small">{error}</p>}
    </motion.section>
  );
}
