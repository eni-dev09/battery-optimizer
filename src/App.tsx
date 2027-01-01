import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import {
  apply as applyCore,
  applyPowerTweaks,
  getLiveActivity,
  getLogs,
  getSystemDetails,
  killProcessByName,
  relaunchAsAdmin,
  restorePowerSnapshot,
  rollback as rollbackCore,
  scan,
  setPowerScheme,
  type LiveActivityDto,
  type LogEventDto,
  type StatusDto,
  type SystemDetailsDto,
} from "./api";

type Tab = "power" | "activity" | "logs";

const BOOST_OPTIONS = [
  { value: 0, label: "Désactivé (froid / silence)" },
  { value: 1, label: "Activé" },
  { value: 2, label: "Agressif (défaut)" },
  { value: 3, label: "Efficace activé" },
  { value: 4, label: "Efficace agressif" },
];

function formatDuration(minutes: number | null): string {
  if (minutes == null || minutes <= 0) return "—";
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h}h ${m.toString().padStart(2, "0")}` : `${m} min`;
}

function formatTimeout(minutes: number | null | undefined): string {
  if (minutes == null) return "—";
  return minutes === 0 ? "Jamais" : `${minutes} min`;
}

function formatDate(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : date.toLocaleString("fr-FR");
}

function formatMem(mb: number): string {
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} Go` : `${mb} Mo`;
}

export default function App() {
  const [tab, setTab] = useState<Tab>("power");
  const [status, setStatus] = useState<StatusDto | null>(null);
  const [details, setDetails] = useState<SystemDetailsDto | null>(null);
  const [live, setLive] = useState<LiveActivityDto | null>(null);
  const [liveAuto, setLiveAuto] = useState(true);
  const [logs, setLogs] = useState<LogEventDto[] | null>(null);
  const [logFilter, setLogFilter] = useState("all");

  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [killTarget, setKillTarget] = useState<string | null>(null);

  const [dispAc, setDispAc] = useState(10);
  const [dispDc, setDispDc] = useState(5);
  const [sleepAc, setSleepAc] = useState(30);
  const [sleepDc, setSleepDc] = useState(10);
  const [cpuAc, setCpuAc] = useState(100);
  const [cpuDc, setCpuDc] = useState(80);
  const [boostAc, setBoostAc] = useState(2);
  const [boostDc, setBoostDc] = useState(3);

  const refreshAll = useCallback(async (keepNotice = false) => {
    setBusy(true);
    if (!keepNotice) setNotice(null);
    try {
      const [s, d] = await Promise.all([scan(), getSystemDetails()]);
      setStatus(s);
      setDetails(d);
      if (d.current_values.display_ac_min != null) setDispAc(d.current_values.display_ac_min);
      if (d.current_values.display_dc_min != null) setDispDc(d.current_values.display_dc_min);
      if (d.current_values.sleep_ac_min != null) setSleepAc(d.current_values.sleep_ac_min);
      if (d.current_values.sleep_dc_min != null) setSleepDc(d.current_values.sleep_dc_min);
      if (d.current_values.cpu_max_ac != null) setCpuAc(d.current_values.cpu_max_ac);
      if (d.current_values.cpu_max_dc != null) setCpuDc(d.current_values.cpu_max_dc);
      if (d.current_values.boost_ac != null) setBoostAc(d.current_values.boost_ac);
      if (d.current_values.boost_dc != null) setBoostDc(d.current_values.boost_dc);
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusy(false);
    }

    getLogs(200).then(setLogs).catch(() => setLogs([]));
    getLiveActivity().then(setLive).catch(() => null);
  }, []);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  useEffect(() => {
    const unlisten = listen("power-changed", () => {
      void refreshAll(true);
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [refreshAll]);

  // Auto-refresh 3s quand l'onglet Activité est ouvert
  useEffect(() => {
    if (tab !== "activity" || !liveAuto) return;
    const id = window.setInterval(() => {
      getLiveActivity().then(setLive).catch(() => null);
    }, 3000);
    return () => window.clearInterval(id);
  }, [tab, liveAuto]);

  const handleSwitchScheme = async (guid: string, name: string) => {
    setBusy(true);
    setNotice(null);
    try {
      await setPowerScheme(guid);
      setNotice({ kind: "ok", text: `Schéma activé : ${name}` });
      await refreshAll(true);
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
      setBusy(false);
    }
  };

  const handleApplyTweaks = async () => {
    setBusy(true);
    setNotice(null);
    try {
      await applyPowerTweaks({
        displayAcMin: dispAc,
        displayDcMin: dispDc,
        sleepAcMin: sleepAc,
        sleepDcMin: sleepDc,
        cpuMaxAc: cpuAc,
        cpuMaxDc: cpuDc,
        boostAc,
        boostDc,
      });
      if ((status?.plan.actions.length ?? 0) > 0) {
        await applyCore().catch(() => null);
      }
      setNotice({
        kind: "ok",
        text: "Paramètres appliqués et journalisés. Sauvegarde persistante enregistrée.",
      });
      await refreshAll(true);
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
      setBusy(false);
    }
  };

  const handlePresetEco = () => {
    setDispAc(10);
    setDispDc(3);
    setSleepAc(20);
    setSleepDc(10);
    setCpuAc(90);
    setCpuDc(75);
    setBoostAc(3);
    setBoostDc(0);
  };

  const handleRestore = async () => {
    setBusy(true);
    setNotice(null);
    try {
      await restorePowerSnapshot();
      await rollbackCore().catch(() => null);
      setNotice({ kind: "ok", text: "Configuration initiale restaurée." });
      await refreshAll(true);
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
      setBusy(false);
    }
  };

  const handleKillConfirm = async () => {
    if (!killTarget) return;
    const name = killTarget;
    setKillTarget(null);
    try {
      await killProcessByName(name);
      setNotice({ kind: "ok", text: `Processus arrêté : ${name}` });
      getLiveActivity().then(setLive).catch(() => null);
      getLogs(200).then(setLogs).catch(() => null);
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
    }
  };

  const handleElevate = async () => {
    try {
      await relaunchAsAdmin();
    } catch (err) {
      setNotice({ kind: "err", text: err instanceof Error ? err.message : String(err) });
    }
  };

  const cv = details?.current_values;
  const hw = details?.battery_hw;
  const visibleLogs = (logs ?? []).filter(
    (l) => logFilter === "all" || l.result === logFilter || l.level === logFilter,
  );

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-dot" />
          <div>
            <div className="brand-name">Battery Optimizer</div>
            <div className="brand-sub">Gestion d’énergie</div>
          </div>
        </div>

        <nav className="nav" aria-label="Navigation">
          <button
            className={`nav-btn ${tab === "power" ? "active" : ""}`}
            onClick={() => setTab("power")}
          >
            Alimentation & Profils
          </button>
          <button
            className={`nav-btn ${tab === "activity" ? "active" : ""}`}
            onClick={() => setTab("activity")}
          >
            Activité CPU & Veille
          </button>
          <button
            className={`nav-btn ${tab === "logs" ? "active" : ""}`}
            onClick={() => setTab("logs")}
          >
            Journal ({logs?.length ?? 0})
          </button>
        </nav>

        <div className="sidebar-foot">
          <div className="sys-line">
            <span>Alimentation</span>
            <strong>
              {details?.on_ac === true
                ? "Secteur (AC)"
                : details?.on_ac === false
                  ? "Batterie"
                  : "Inconnue"}
            </strong>
          </div>
          <div className="sys-line">
            <span>Batterie</span>
            <strong>
              {details?.battery_present && details.capacity_percent != null
                ? `${details.capacity_percent}% (${formatDuration(details.remaining_minutes)})`
                : "Aucune (PC fixe)"}
            </strong>
          </div>
          <div className="sys-line">
            <span>RAM utilisée</span>
            <strong>
              {details ? `${details.ram_used_gb.toFixed(1)} / ${details.ram_total_gb.toFixed(0)} Go` : "—"}
            </strong>
          </div>
          <div className="sys-line">
            <span>Privilèges</span>
            <strong>{details?.is_elevated ? "Administrateur" : "Standard"}</strong>
          </div>

          {details && !details.is_elevated && status?.platform === "windows" && (
            <button className="btn btn-outline full" onClick={() => void handleElevate()}>
              Relancer en admin
            </button>
          )}
        </div>
      </aside>

      <main className="workspace">
        <header className="topbar">
          <div>
            <h1>
              {tab === "power"
                ? "Alimentation & Profils"
                : tab === "activity"
                  ? "Activité CPU & Blocages de veille"
                  : "Journal des opérations"}
            </h1>
            <p className="muted">
              Schéma actif : <strong>{details?.active_scheme ?? "—"}</strong>
            </p>
          </div>
          <div className="topbar-actions">
            {details?.can_restore && (
              <button
                className="btn btn-outline"
                onClick={() => void handleRestore()}
                disabled={busy}
                title={
                  details.backup_scheme_name
                    ? `Revenir à : ${details.backup_scheme_name}`
                    : "Restaurer l'état initial"
                }
              >
                Restaurer ({details.backup_scheme_name ?? "initial"})
              </button>
            )}
            <button className="btn btn-outline" onClick={() => void refreshAll()} disabled={busy}>
              {busy ? "Actualisation…" : "Actualiser"}
            </button>
          </div>
        </header>

        {notice && (
          <div className={`alert ${notice.kind === "err" ? "alert-err" : "alert-ok"}`}>
            {notice.text}
          </div>
        )}

        {tab === "power" && (
          <div className="content-stack">
            <section className="kpi-row">
              <div className="panel kpi">
                <span className="kpi-label">Extinction écran</span>
                <strong className="kpi-val">{formatTimeout(cv?.display_ac_min)}</strong>
                <span className="kpi-sub">Batterie : {formatTimeout(cv?.display_dc_min)}</span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">Mise en veille</span>
                <strong className="kpi-val">{formatTimeout(cv?.sleep_ac_min)}</strong>
                <span className="kpi-sub">Batterie : {formatTimeout(cv?.sleep_dc_min)}</span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">CPU Min / Max (Secteur)</span>
                <strong className="kpi-val">
                  {cv?.cpu_min_ac ?? "—"}% / {cv?.cpu_max_ac ?? "—"}%
                </strong>
                <span className="kpi-sub">
                  Batterie : {cv?.cpu_min_dc ?? "—"}% / {cv?.cpu_max_dc ?? "—"}%
                </span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">
                  {hw ? "Santé batterie" : "Blocages veille"}
                </span>
                <strong className="kpi-val">
                  {hw
                    ? `${hw.health_percent ?? "—"}%`
                    : (details?.sleep_blockers.length ?? 0)}
                </strong>
                <span className="kpi-sub">
                  {hw
                    ? `${hw.full_charge_mwh ?? "?"}/${hw.design_capacity_mwh ?? "?"} mWh · ${hw.cycle_count ?? "?"} cycles`
                    : "requête(s) active(s)"}
                </span>
              </div>
            </section>

            <section className="two-col">
              <div className="panel">
                <div className="panel-head">
                  <h2>Schémas d’alimentation Windows</h2>
                </div>
                {!details || details.schemes.length === 0 ? (
                  <p className="muted">Aucun schéma détecté.</p>
                ) : (
                  <ul className="scheme-list">
                    {details.schemes.map((sc) => (
                      <li key={sc.guid} className={`scheme-row ${sc.active ? "is-active" : ""}`}>
                        <div>
                          <div className="scheme-name">{sc.name}</div>
                          <div className="scheme-guid">{sc.guid}</div>
                        </div>
                        {sc.active ? (
                          <span className="tag-active">Actif</span>
                        ) : (
                          <button
                            className="btn btn-sm"
                            disabled={busy}
                            onClick={() => void handleSwitchScheme(sc.guid, sc.name)}
                          >
                            Activer
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="panel">
                <div className="panel-head">
                  <h2>Réglages directs du schéma actif</h2>
                  <button className="btn btn-sm" onClick={handlePresetEco} type="button">
                    Préréglage Éco
                  </button>
                </div>

                <div className="form-grid">
                  <label className="field">
                    <span>Écran secteur (min, 0=jamais)</span>
                    <input
                      type="number"
                      min={0}
                      max={240}
                      value={dispAc}
                      onChange={(e) => setDispAc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>Écran batterie (min, 0=jamais)</span>
                    <input
                      type="number"
                      min={0}
                      max={240}
                      value={dispDc}
                      onChange={(e) => setDispDc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>Veille secteur (min, 0=jamais)</span>
                    <input
                      type="number"
                      min={0}
                      max={480}
                      value={sleepAc}
                      onChange={(e) => setSleepAc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>Veille batterie (min, 0=jamais)</span>
                    <input
                      type="number"
                      min={0}
                      max={480}
                      value={sleepDc}
                      onChange={(e) => setSleepDc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>CPU Max secteur (%)</span>
                    <input
                      type="number"
                      min={30}
                      max={100}
                      value={cpuAc}
                      onChange={(e) => setCpuAc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>CPU Max batterie (%)</span>
                    <input
                      type="number"
                      min={30}
                      max={100}
                      value={cpuDc}
                      onChange={(e) => setCpuDc(Number(e.target.value))}
                    />
                  </label>
                  <label className="field">
                    <span>Turbo Boost secteur</span>
                    <select
                      className="select"
                      value={boostAc}
                      onChange={(e) => setBoostAc(Number(e.target.value))}
                    >
                      {BOOST_OPTIONS.map((o) => (
                        <option key={o.value} value={o.value}>
                          {o.label}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    <span>Turbo Boost batterie</span>
                    <select
                      className="select"
                      value={boostDc}
                      onChange={(e) => setBoostDc(Number(e.target.value))}
                    >
                      {BOOST_OPTIONS.map((o) => (
                        <option key={o.value} value={o.value}>
                          {o.label}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>

                <div className="panel-foot">
                  <button
                    className="btn btn-primary"
                    onClick={() => void handleApplyTweaks()}
                    disabled={busy}
                  >
                    {busy ? "Application…" : "Appliquer ces réglages"}
                  </button>
                </div>
              </div>
            </section>
          </div>
        )}

        {tab === "activity" && (
          <div className="content-stack">
            <section className="kpi-row">
              <div className="panel kpi">
                <span className="kpi-label">Charge CPU globale</span>
                <strong className="kpi-val">{live ? `${live.total_cpu_percent.toFixed(1)} %` : "—"}</strong>
                <span className="kpi-sub">{liveAuto ? "Live · 3 s" : "En pause"}</span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">Mémoire RAM</span>
                <strong className="kpi-val">
                  {live ? `${live.ram_used_gb.toFixed(1)} / ${live.ram_total_gb.toFixed(0)} Go` : "—"}
                </strong>
                <span className="kpi-sub">{live ? `${live.ram_percent} % utilisés` : "—"}</span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">Blocages veille</span>
                <strong className="kpi-val">{details?.sleep_blockers.length ?? 0}</strong>
                <span className="kpi-sub">requête(s) active(s)</span>
              </div>
              <div className="panel kpi">
                <span className="kpi-label">Mesure automatique</span>
                <button
                  className="btn btn-sm"
                  style={{ marginTop: 6 }}
                  onClick={() => setLiveAuto((v) => !v)}
                >
                  {liveAuto ? "Mettre en pause" : "Reprendre (3 s)"}
                </button>
              </div>
            </section>

            <div className="panel">
              <div className="panel-head">
                <h2>Processus actifs (regroupés par application)</h2>
              </div>
              {!live ? (
                <p className="muted">Mesure en cours…</p>
              ) : live.processes.length === 0 ? (
                <p className="muted">Aucune donnée processus disponible.</p>
              ) : (
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Application</th>
                      <th>Instances</th>
                      <th>CPU temps réel</th>
                      <th>Mémoire RAM</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    {live.processes.map((p) => (
                      <tr key={p.name}>
                        <td>
                          <strong>{p.name}</strong>
                        </td>
                        <td className="num">{p.count}</td>
                        <td className="num">{p.cpu_percent.toFixed(1)} %</td>
                        <td className="num">{formatMem(p.memory_mb)}</td>
                        <td style={{ textAlign: "right" }}>
                          <button
                            className="btn btn-sm"
                            onClick={() => setKillTarget(p.name)}
                          >
                            Terminer
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>

            <div className="panel">
              <div className="panel-head">
                <h2>Blocages de mise en veille (powercfg /requests)</h2>
              </div>
              {!details || details.sleep_blockers.length === 0 ? (
                <p className="muted">Aucun processus ou pilote ne bloque la mise en veille.</p>
              ) : (
                <ul className="blocker-list">
                  {details.sleep_blockers.map((b, i) => (
                    <li key={i}>
                      <code>{b}</code>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}

        {tab === "logs" && (
          <div className="panel">
            <div className="panel-head">
              <h2>Événements enregistrés</h2>
              <select
                className="select"
                value={logFilter}
                onChange={(e) => setLogFilter(e.target.value)}
              >
                <option value="all">Tous</option>
                <option value="applied">Appliqués</option>
                <option value="skipped">Ignorés</option>
                <option value="failed">Échecs</option>
                <option value="rolled_back">Annulés</option>
              </select>
            </div>
            {visibleLogs.length === 0 ? (
              <p className="muted">Aucun événement.</p>
            ) : (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Date</th>
                    <th>Événement</th>
                    <th>Avant → Après</th>
                    <th>Résultat</th>
                  </tr>
                </thead>
                <tbody>
                  {visibleLogs.map((l, idx) => (
                    <tr key={`${l.timestamp}-${idx}`}>
                      <td className="num">{formatDate(l.timestamp)}</td>
                      <td>{l.event}</td>
                      <td>
                        {l.before || l.after
                          ? `${l.before ?? "—"} → ${l.after ?? "—"}`
                          : l.action_id
                            ? `${l.action_id} · ${l.key ?? ""}`
                            : "—"}
                      </td>
                      <td>{l.error ? `${l.result} (${l.error})` : l.result}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}
      </main>

      {killTarget && (
        <div className="modal-backdrop" role="presentation" onClick={() => setKillTarget(null)}>
          <div
            className="modal"
            role="dialog"
            aria-modal="true"
            onClick={(e) => e.stopPropagation()}
          >
            <h2>Terminer {killTarget} ?</h2>
            <p className="muted">
              Toutes les instances de <strong>{killTarget}</strong> seront fermées immédiatement.
            </p>
            <div className="modal-actions">
              <button className="btn btn-outline" onClick={() => setKillTarget(null)}>
                Annuler
              </button>
              <button className="btn btn-primary" onClick={() => void handleKillConfirm()}>
                Terminer
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}