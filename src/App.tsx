import { useCallback, useEffect, useState } from "react";
import {
  apply as applyOptimizations,
  getLogs,
  getSystemDetails,
  getTopProcesses,
  rollback as rollbackOptimizations,
  scan,
  type ApplyResultDto,
  type EntryDto,
  type LogEventDto,
  type ProcessInfoDto,
  type StatusDto,
  type SystemDetailsDto,
} from "./api";

type ConfirmKind = "apply" | "rollback" | null;

function kindLabel(kind: string): string {
  switch (kind) {
    case "applied":
      return "Appliqué";
    case "skipped":
      return "Ignoré";
    case "failed":
      return "Échec";
    case "rolled_back":
      return "Annulé";
    default:
      return kind;
  }
}

function kindClass(kind: string): string {
  switch (kind) {
    case "applied":
      return "applied";
    case "skipped":
      return "skipped";
    case "failed":
      return "failed";
    case "rolled_back":
      return "rolled-back";
    default:
      return "";
  }
}

function platformLabel(platform: string): string {
  switch (platform) {
    case "windows":
      return "Windows";
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    default:
      return platform;
  }
}

function formatDate(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : date.toLocaleString("fr-FR");
}

function formatDuration(minutes: number | null): string {
  if (minutes == null || minutes <= 0) return "—";
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h}h ${m.toString().padStart(2, "0")}min` : `${m} min`;
}

export default function App() {
  const [status, setStatus] = useState<StatusDto | null>(null);
  const [details, setDetails] = useState<SystemDetailsDto | null>(null);
  const [processes, setProcesses] = useState<ProcessInfoDto[] | null>(null);
  const [result, setResult] = useState<ApplyResultDto | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [canRollback, setCanRollback] = useState(false);
  const [confirmKind, setConfirmKind] = useState<ConfirmKind>(null);

  const [logs, setLogs] = useState<LogEventDto[] | null>(null);
  const [logsError, setLogsError] = useState<string | null>(null);
  const [logsLoading, setLogsLoading] = useState(false);
  const [logFilter, setLogFilter] = useState<string>("all");

  const loadLogs = useCallback(async () => {
    setLogsLoading(true);
    setLogsError(null);
    try {
      setLogs(await getLogs(200));
    } catch (err) {
      setLogsError(err instanceof Error ? err.message : String(err));
    } finally {
      setLogsLoading(false);
    }
  }, []);

  const load = useCallback(
    async (preserveBanner = false) => {
      setBusy(true);
      setError(null);
      if (!preserveBanner) {
        setResult(null);
        setMessage(null);
        setWarning(null);
      }
      try {
        const [scanData, sysDetails] = await Promise.all([scan(), getSystemDetails()]);
        setStatus(scanData);
        setDetails(sysDetails);
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        setBusy(false);
        await loadLogs();
      }

      // Chargement non bloquant des processus consommateurs
      getTopProcesses()
        .then(setProcesses)
        .catch(() => setProcesses([]));
    },
    [loadLogs],
  );

  useEffect(() => {
    void load();
  }, [load]);

  const actions = status?.plan.actions ?? [];
  const hasActions = actions.length > 0;
  const settingsCount = actions.reduce((total, action) => total + action.settings.length, 0);

  const executeApply = async () => {
    setConfirmKind(null);
    setBusy(true);
    setError(null);
    setWarning(null);
    try {
      const res = await applyOptimizations();
      setResult(res);
      setMessage(res.message);
      setWarning(res.journal_warning ? `Journal non écrit : ${res.journal_warning}` : null);
      if (res.entries.some((e) => e.kind === "applied")) {
        setCanRollback(true);
      }
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      void loadLogs();
    } finally {
      setBusy(false);
    }
  };

  const executeRollback = async () => {
    setConfirmKind(null);
    setBusy(true);
    setError(null);
    setWarning(null);
    try {
      const res = await rollbackOptimizations();
      setMessage(`${res.restored} réglage(s) restauré(s).`);
      setWarning(res.journal_warning ? `Journal non écrit : ${res.journal_warning}` : null);
      setCanRollback(false);
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      void loadLogs();
    } finally {
      setBusy(false);
    }
  };

  // Fusionne la sonde native rapide et la télémétrie batterie-core
  const batteryPresent = details?.battery_present || status?.battery.present || false;
  const capacityPct = details?.capacity_percent ?? status?.battery.capacity_percent ?? null;
  const healthPct = status?.battery.health_percent ?? null;
  const powerLabel =
    details?.on_ac === true
      ? "Secteur (AC)"
      : details?.on_ac === false
        ? "Sur batterie"
        : status?.power_source ?? "inconnue";

  const visibleLogs = (logs ?? []).filter(
    (log) => logFilter === "all" || log.result === logFilter || log.level === logFilter,
  );

  return (
    <div className="app">
      <header className="header">
        <div>
          <h1>Battery Optimizer</h1>
          <p className="subtitle">
            {status
              ? `${platformLabel(status.platform)} · Alimentation : ${powerLabel}`
              : "Analyse de la machine…"}
            {details?.active_scheme ? ` · Schéma : ${details.active_scheme}` : ""}
          </p>
        </div>
        <div className="header-actions">
          {details && (
            <span className={`badge ${details.is_elevated ? "safe" : "moderate"}`}>
              {details.is_elevated ? "Administrateur" : "Droits limités"}
            </span>
          )}
          <button className="ghost" onClick={() => void load()} disabled={busy}>
            {busy ? "Analyse…" : "Analyser"}
          </button>
        </div>
      </header>

      {details && !details.is_elevated && status?.platform === "windows" && (
        <div className="banner warning" role="alert">
          Application lancée sans droits administrateur : la lecture fonctionne, mais certains
          réglages système (schéma d’alimentation, CPU) nécessitent « Exécuter en tant
          qu’administrateur ».
        </div>
      )}

      {error && (
        <div className="banner error" role="alert">
          {error}
        </div>
      )}
      {warning && (
        <div className="banner warning" role="alert">
          {warning}
        </div>
      )}
      {message && (
        <div className="banner success" role="status">
          {message}
        </div>
      )}

      {status && (
        <section className="grid">
          <div className="card battery">
            <h2>Batterie & Énergie</h2>
            <div className="battery-value">
              {batteryPresent && capacityPct != null ? `${capacityPct}%` : "Secteur / Fixe"}
            </div>
            <p className="muted">
              {batteryPresent ? (
                <>
                  Autonomie restante : <strong>{formatDuration(details?.remaining_minutes ?? null)}</strong>
                  {" · "}Santé : <strong>{healthPct != null ? `${healthPct}%` : "—"}</strong>
                  {details?.battery_saver_active ? " · Économiseur Windows actif" : ""}
                </>
              ) : (
                "Aucune batterie détectée sur cet appareil (PC fixe ou batterie désactivée)."
              )}
            </p>
          </div>

          <div className="card summary">
            <h2>Optimisations</h2>
            <div className="summary-value">{actions.length}</div>
            <p className="muted">action(s) proposée(s) actuellement</p>
          </div>
        </section>
      )}

      <section className="grid-equal">
        <div className="card">
          <h2>Processus les plus actifs</h2>
          {processes === null ? (
            <p className="muted small">Mesure en cours…</p>
          ) : processes.length === 0 ? (
            <p className="muted small">Aucun processus mesuré.</p>
          ) : (
            <ul className="compact-list">
              {processes.map((p, i) => (
                <li key={`${p.name}-${i}`} className="compact-item">
                  <span>{p.name}</span>
                  <code className="chip">{p.cpu_percent} s CPU</code>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="card">
          <h2>Blocages de mise en veille</h2>
          {!details ? (
            <p className="muted small">Analyse…</p>
          ) : details.sleep_blockers.length === 0 ? (
            <p className="muted small">Aucun programme ou périphérique ne bloque la veille.</p>
          ) : (
            <ul className="compact-list">
              {details.sleep_blockers.map((b, i) => (
                <li key={i} className="compact-item">
                  <code className="chip">{b}</code>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <section className="actions">
        <div className="actions-header">
          <h2>Actions proposées</h2>
          <div className="actions-buttons">
            <button
              className="primary"
              onClick={() => setConfirmKind("apply")}
              disabled={busy || !hasActions}
            >
              {busy ? "Traitement…" : "Appliquer les optimisations"}
            </button>
            <button
              className="ghost"
              onClick={() => setConfirmKind("rollback")}
              disabled={busy || !canRollback}
            >
              Annuler (rollback)
            </button>
          </div>
        </div>

        {!status ? (
          <p className="muted">Chargement…</p>
        ) : actions.length === 0 ? (
          <p className="muted">Aucune action à proposer pour l’état actuel de cette machine.</p>
        ) : (
          <ul className="action-list">
            {actions.map((action) => (
              <li key={action.id} className="action-card">
                <div className="action-top">
                  <h3>{action.title}</h3>
                  <span className={`badge ${action.risk}`}>
                    {action.risk === "safe" ? "Sûr" : "Modéré"}
                  </span>
                  {action.reversible && <span className="badge neutral">Réversible</span>}
                </div>
                <p className="muted">{action.description}</p>
                <div className="settings">
                  {action.settings.map((setting) => (
                    <code key={setting.key} className="chip">
                      {setting.key} = {setting.value}
                    </code>
                  ))}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      {result && (
        <section className="card result">
          <h2>Résultat de l'application</h2>
          <ul className="result-list">
            {result.entries.map((entry: EntryDto, index: number) => (
              <li
                key={`${entry.action_id}-${entry.key}-${index}`}
                className={`result-item ${kindClass(entry.kind)}`}
              >
                <span className="result-kind">{kindLabel(entry.kind)}</span>
                <span className="muted">
                  {entry.action_id} · {entry.key}
                </span>
                <span className="detail">{entry.detail}</span>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section className="card journal" aria-labelledby="journal-title">
        <div className="actions-header">
          <h2 id="journal-title">Journal</h2>
          <div className="actions-buttons">
            <label className="muted small">
              Filtre{" "}
              <select
                value={logFilter}
                onChange={(event) => setLogFilter(event.target.value)}
                aria-label="Filtrer le journal"
              >
                <option value="all">Tous</option>
                <option value="applied">Appliqués</option>
                <option value="skipped">Ignorés</option>
                <option value="failed">Échecs</option>
                <option value="rolled_back">Annulés</option>
              </select>
            </label>
            <button className="ghost" onClick={() => void loadLogs()} disabled={logsLoading}>
              {logsLoading ? "Chargement…" : "Actualiser"}
            </button>
          </div>
        </div>

        {logsError ? (
          <p className="banner error" role="alert">
            Journal illisible : {logsError}
          </p>
        ) : logs === null ? (
          <p className="muted">Chargement du journal…</p>
        ) : visibleLogs.length === 0 ? (
          <p className="muted">Aucun événement pour ce filtre.</p>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th scope="col">Date</th>
                  <th scope="col">Événement</th>
                  <th scope="col">Réglage</th>
                  <th scope="col">Avant → après</th>
                  <th scope="col">Résultat</th>
                  <th scope="col">Durée</th>
                </tr>
              </thead>
              <tbody>
                {visibleLogs.map((log, index) => (
                  <tr key={`${log.timestamp}-${index}`}>
                    <td>{formatDate(log.timestamp)}</td>
                    <td>{log.event}</td>
                    <td>
                      {log.action_id ?? "—"}
                      {log.key ? ` · ${log.key}` : ""}
                    </td>
                    <td>
                      {log.before ?? "—"} → {log.after ?? "—"}
                    </td>
                    <td>
                      {log.error ? `${kindLabel(log.result)} : ${log.error}` : kindLabel(log.result)}
                    </td>
                    <td>{log.duration_ms} ms</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {confirmKind && (
        <div className="modal-backdrop" role="presentation" onClick={() => setConfirmKind(null)}>
          <div
            className="modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="modal-title"
            onClick={(e) => e.stopPropagation()}
          >
            <h2 id="modal-title">
              {confirmKind === "apply"
                ? "Confirmer les optimisations"
                : "Confirmer l'annulation (rollback)"}
            </h2>
            <p className="muted">
              {confirmKind === "apply"
                ? `Appliquer ${settingsCount} réglage(s) sur ${actions.length} action(s) ? Les valeurs précédentes sont conservées pendant cette session pour pouvoir revenir en arrière.`
                : "Restaurer toutes les valeurs système modifiées pendant cette session ?"}
            </p>
            <div className="modal-actions">
              <button className="ghost" onClick={() => setConfirmKind(null)}>
                Annuler
              </button>
              <button
                className="primary"
                onClick={() => void (confirmKind === "apply" ? executeApply() : executeRollback())}
              >
                Confirmer
              </button>
            </div>
          </div>
        </div>
      )}

      <footer className="footer">
        Optimisations standard et réversibles. Aucune modification du BIOS/firmware, d'undervolting
        ou de services critiques. En cas de doute, utilisez « Annuler (rollback) ».
      </footer>
    </div>
  );
}