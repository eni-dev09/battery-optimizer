import { useCallback, useEffect, useState } from "react";
import {
  apply as applyOptimizations,
  getLogs,
  rollback as rollbackOptimizations,
  scan,
  type ApplyResultDto,
  type EntryDto,
  type LogEventDto,
  type StatusDto,
} from "./api";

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

/** Explication affichée à la place d'une valeur absente (jamais de 0 ou 100 inventé). */
const UNAVAILABLE_HINT =
  "Indisponible : la télémétrie n'a pas pu être lue (outil absent, délai dépassé ou données manquantes).";

export default function App() {
  const [status, setStatus] = useState<StatusDto | null>(null);
  const [result, setResult] = useState<ApplyResultDto | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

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

  const load = useCallback(async () => {
    setError(null);
    try {
      const data = await scan();
      setStatus(data);
      setResult(null);
      setMessage(null);
      setWarning(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void load();
    void loadLogs();
  }, [load, loadLogs]);

  const actions = status?.plan.actions ?? [];
  const hasActions = actions.length > 0;
  const settingsCount = actions.reduce((total, action) => total + action.settings.length, 0);

  const handleApply = async () => {
    const confirmed = window.confirm(
      `Appliquer ${settingsCount} réglage(s) sur ${actions.length} action(s) ?\n\n` +
        "Les valeurs précédentes sont conservées pour le rollback pendant cette session. " +
        "Après un redémarrage de l'application, le rollback automatique n'est plus disponible.",
    );
    if (!confirmed) return;

    setBusy(true);
    setError(null);
    setWarning(null);
    try {
      const res = await applyOptimizations();
      setResult(res);
      setMessage(res.message);
      setWarning(res.journal_warning ? `Journal non écrit : ${res.journal_warning}` : null);
      await load();
      void loadLogs();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      void loadLogs();
    } finally {
      setBusy(false);
    }
  };

  const handleRollback = async () => {
    const confirmed = window.confirm("Annuler les optimisations appliquées pendant cette session ?");
    if (!confirmed) return;

    setBusy(true);
    setError(null);
    setWarning(null);
    try {
      const res = await rollbackOptimizations();
      setMessage(`${res.restored} réglage(s) restauré(s).`);
      setWarning(res.journal_warning ? `Journal non écrit : ${res.journal_warning}` : null);
      await load();
      void loadLogs();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      void loadLogs();
    } finally {
      setBusy(false);
    }
  };

  const batteryUnavailable = status?.battery.capacity_percent == null;
  const healthUnavailable = status?.battery.health_percent == null;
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
              ? `${platformLabel(status.platform)} · alimentation : ${status.power_source}`
              : "Analyse de la machine…"}
          </p>
        </div>
        <div className="header-actions">
          <button className="ghost" onClick={() => void load()} disabled={busy}>
            Analyser
          </button>
        </div>
      </header>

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
            <h2>Batterie</h2>
            <div className="battery-value">
              {status.battery.present && !batteryUnavailable
                ? `${status.battery.capacity_percent}%`
                : "—"}
            </div>
            <p className="muted">
              Santé estimée :{" "}
              {healthUnavailable ? "—" : `${status.battery.health_percent}%`}
            </p>
            {(batteryUnavailable || healthUnavailable) && (
              <p className="muted small">{UNAVAILABLE_HINT}</p>
            )}
            <p className="muted small">{status.note}</p>
          </div>

          <div className="card summary">
            <h2>Optimisations</h2>
            <div className="summary-value">{actions.length}</div>
            <p className="muted">action(s) prises en charge sur cette plateforme</p>
          </div>
        </section>
      )}

      <section className="actions">
        <div className="actions-header">
          <h2>Actions proposées</h2>
          <div className="actions-buttons">
            <button className="primary" onClick={handleApply} disabled={busy || !hasActions}>
              {busy ? "Traitement…" : "Appliquer les optimisations"}
            </button>
            <button className="ghost" onClick={handleRollback} disabled={busy}>
              Annuler (rollback)
            </button>
          </div>
        </div>

        {!status ? (
          <p className="muted">Chargement…</p>
        ) : actions.length === 0 ? (
          <p className="muted">
            Aucune action à proposer : batterie absente, télémétrie indisponible, plateforme
            sans adaptateur (Linux) ou schéma déjà optimal.
          </p>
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

      <footer className="footer">
        Optimisations standard et réversibles. Aucune modification du BIOS/firmware, d'undervolting
        ou de services critiques. Wi-Fi, Bluetooth et multimédia ne sont pas pris en charge. En cas de
        doute, utilisez « Annuler (rollback) ».
      </footer>
    </div>
  );
}
