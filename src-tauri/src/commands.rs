use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use serde::Serialize;
use tauri::State;

use battery_core::engine::{apply_plan, rollback_snapshot, Entry, SnapshotEntry};
use battery_core::model::{Plan, Platform, PowerSource};
use battery_core::plan::build_plan;
use battery_core::safety::validate_plan;

use crate::journal::{self, rfc3339_utc, Event};
use crate::platform::{current_platform, gather_facts, CurrentAdapter};

pub struct AppState {
    pub adapter: std::sync::Mutex<CurrentAdapter>,
    pub last_snapshot: std::sync::Mutex<Option<Vec<SnapshotEntry>>>,
    pub journal_dir: PathBuf,
}

impl AppState {
    pub fn new(journal_dir: PathBuf) -> Self {
        Self {
            adapter: std::sync::Mutex::new(CurrentAdapter::new()),
            last_snapshot: std::sync::Mutex::new(None),
            journal_dir,
        }
    }
}

#[derive(Serialize)]
pub struct SettingDto {
    pub key: String,
    pub value: String,
    pub revert: String,
}

#[derive(Serialize)]
pub struct ActionDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub risk: String,
    pub reversible: bool,
    pub settings: Vec<SettingDto>,
}

#[derive(Serialize)]
pub struct BatteryDto {
    pub present: bool,
    pub capacity_percent: Option<u8>,
    pub health_percent: Option<u8>,
}

#[derive(Serialize)]
pub struct PlanDto {
    pub actions: Vec<ActionDto>,
}

#[derive(Serialize)]
pub struct StatusDto {
    pub platform: String,
    pub power_source: String,
    pub battery: BatteryDto,
    pub plan: PlanDto,
    pub note: String,
}

#[derive(Serialize)]
pub struct EntryDto {
    pub kind: String,
    pub action_id: String,
    pub key: String,
    pub detail: String,
}

#[derive(Serialize)]
pub struct ApplyResultDto {
    pub success: bool,
    pub message: String,
    pub entries: Vec<EntryDto>,
    /// Renseigné si le journal n'a pas pu être écrit (jamais silencieux).
    pub journal_warning: Option<String>,
}

#[derive(Serialize)]
pub struct RollbackResultDto {
    pub restored: usize,
    pub journal_warning: Option<String>,
}

fn setting_to_dto(setting: &battery_core::model::Setting) -> SettingDto {
    SettingDto {
        key: setting.key.clone(),
        value: setting.value.clone(),
        revert: setting.revert.clone(),
    }
}

fn action_to_dto(action: &battery_core::model::Action) -> ActionDto {
    ActionDto {
        id: action.id.clone(),
        title: action.title.clone(),
        description: action.description.clone(),
        risk: action.risk.as_str().to_string(),
        reversible: action.reversible,
        settings: action.settings.iter().map(setting_to_dto).collect(),
    }
}

fn entry_to_dto(entry: &Entry) -> EntryDto {
    match entry {
        Entry::Applied { action_id, key } => EntryDto {
            kind: "applied".to_string(),
            action_id: action_id.clone(),
            key: key.clone(),
            detail: "Appliqué".to_string(),
        },
        Entry::Skipped { action_id, key, reason } => EntryDto {
            kind: "skipped".to_string(),
            action_id: action_id.clone(),
            key: key.clone(),
            detail: reason.clone(),
        },
        Entry::Failed { action_id, key, error } => EntryDto {
            kind: "failed".to_string(),
            action_id: action_id.clone(),
            key: key.clone(),
            detail: error.clone(),
        },
        Entry::RolledBack { action_id, key } => EntryDto {
            kind: "rolled_back".to_string(),
            action_id: action_id.clone(),
            key: key.clone(),
            detail: "Annulé (rollback)".to_string(),
        },
    }
}

fn new_event(level: &str, event: &str, platform: &str) -> Event {
    Event {
        timestamp: rfc3339_utc(SystemTime::now()),
        level: level.to_string(),
        event: event.to_string(),
        platform: platform.to_string(),
        action_id: None,
        key: None,
        before: None,
        after: None,
        result: String::new(),
        duration_ms: 0,
        error: None,
    }
}

fn planned_value(plan: &Plan, action_id: &str, key: &str) -> Option<String> {
    plan.actions
        .iter()
        .find(|action| action.id == action_id)?
        .settings
        .iter()
        .find(|setting| setting.key == key)
        .map(|setting| setting.value.clone())
}

fn snapshot_before(snapshot: &[SnapshotEntry], action_id: &str, key: &str) -> Option<String> {
    snapshot
        .iter()
        .find(|entry| entry.action_id == action_id && entry.key == key)
        .map(|entry| entry.before.clone())
}

/// Écrit les événements ; retourne la première erreur, sans la masquer.
fn write_journal(dir: &std::path::Path, events: &[Event]) -> Option<String> {
    events
        .iter()
        .find_map(|event| journal::append(dir, event).err())
}

fn note_for(facts_platform: Platform, battery_missing: bool, scheme_saver: bool) -> String {
    if facts_platform == Platform::Linux {
        "Linux : lecture de la batterie uniquement. Aucune optimisation n'est encore disponible sur cette plateforme.".to_string()
    } else if battery_missing {
        "Aucune batterie détectée, ou télémétrie indisponible (outil absent ou délai dépassé).".to_string()
    } else if scheme_saver {
        "Schéma Économie déjà actif. Les réglages fins restent applicables.".to_string()
    } else {
        "Mode sans modification jusqu'à l'action « Appliquer ». Tout est réversible.".to_string()
    }
}

#[tauri::command]
pub fn scan(state: State<'_, AppState>) -> Result<StatusDto, String> {
    let facts = gather_facts();
    let plan = build_plan(&facts);
    let platform = facts.platform.as_str();

    if let Err(error) = validate_plan(&plan) {
        let mut event = new_event("error", "scan", platform);
        event.result = "error".to_string();
        event.error = Some(error.clone());
        let _ = write_journal(&state.journal_dir, &[event]);
        return Err(error);
    }

    let battery = facts.battery.as_ref();
    let battery_dto = BatteryDto {
        present: battery.map(|item| item.present).unwrap_or(false),
        capacity_percent: battery.and_then(|item| item.capacity_percent),
        health_percent: battery.and_then(|item| item.health_percent()),
    };

    let scheme_saver = facts.power_scheme.as_deref() == Some("power_saver");
    let note = note_for(facts.platform, battery.is_none(), scheme_saver);

    Ok(StatusDto {
        platform: platform.to_string(),
        power_source: match facts.power_source {
            PowerSource::Battery => "batterie".to_string(),
            PowerSource::Ac => "secteur".to_string(),
            PowerSource::Unknown => "inconnue".to_string(),
        },
        battery: battery_dto,
        plan: PlanDto {
            actions: plan.actions.iter().map(action_to_dto).collect(),
        },
        note,
    })
}

#[tauri::command]
pub fn apply(state: State<'_, AppState>) -> Result<ApplyResultDto, String> {
    let started = Instant::now();
    let facts = gather_facts();
    let platform = facts.platform.as_str();

    if facts.platform == Platform::Linux {
        return Err(
            "Linux : aucune optimisation n'est disponible dans cette version. Rien n'a été modifié."
                .to_string(),
        );
    }

    let plan = build_plan(&facts);
    if plan.is_empty() {
        return Err(
            "Aucune action à appliquer : batterie absente, télémétrie indisponible ou optimisations déjà actives. Rien n'a été modifié."
                .to_string(),
        );
    }
    validate_plan(&plan)?;

    let mut adapter = state
        .adapter
        .lock()
        .map_err(|_| "Verrou d'état irrécupérable.".to_string())?;
    let outcome = apply_plan(&mut *adapter, &plan);
    drop(adapter);
    let duration_ms = started.elapsed().as_millis() as u64;

    match outcome {
        Ok(report) => {
            let events: Vec<Event> = report
                .entries
                .iter()
                .map(|entry| {
                    let mut event = new_event("info", "apply", platform);
                    event.duration_ms = duration_ms;
                    match entry {
                        Entry::Applied { action_id, key } => {
                            event.action_id = Some(action_id.clone());
                            event.key = Some(key.clone());
                            event.before = snapshot_before(&report.snapshot, action_id, key);
                            event.after = planned_value(&plan, action_id, key);
                            event.result = "applied".to_string();
                        }
                        Entry::Skipped { action_id, key, reason } => {
                            event.level = "warn".to_string();
                            event.action_id = Some(action_id.clone());
                            event.key = Some(key.clone());
                            event.result = "skipped".to_string();
                            event.error = Some(reason.clone());
                        }
                        Entry::Failed { action_id, key, error } => {
                            event.level = "error".to_string();
                            event.action_id = Some(action_id.clone());
                            event.key = Some(key.clone());
                            event.result = "failed".to_string();
                            event.error = Some(error.clone());
                        }
                        Entry::RolledBack { action_id, key } => {
                            event.level = "warn".to_string();
                            event.action_id = Some(action_id.clone());
                            event.key = Some(key.clone());
                            event.result = "rolled_back".to_string();
                        }
                    }
                    event
                })
                .collect();
            let journal_warning = write_journal(&state.journal_dir, &events);

            if let Ok(mut snapshot) = state.last_snapshot.lock() {
                *snapshot = Some(report.snapshot.clone());
            }

            let success = !report.has_failures();
            let message = if success {
                "Optimisations appliquées. Rollback disponible pendant cette session.".to_string()
            } else {
                "Application terminée avec des erreurs. Consultez le détail.".to_string()
            };
            Ok(ApplyResultDto {
                success,
                message,
                entries: report.entries.iter().map(entry_to_dto).collect(),
                journal_warning,
            })
        }
        Err(error) => {
            let mut event = new_event("error", "apply", platform);
            event.result = "failed".to_string();
            event.duration_ms = duration_ms;
            event.error = Some(error.clone());
            let _ = write_journal(&state.journal_dir, &[event]);
            Err(error)
        }
    }
}

#[tauri::command]
pub fn rollback(state: State<'_, AppState>) -> Result<RollbackResultDto, String> {
    let platform = current_platform();
    let snapshot = state
        .last_snapshot
        .lock()
        .map_err(|_| "Verrou d'état irrécupérable.".to_string())?
        .clone()
        .ok_or_else(|| {
            "Rollback indisponible : aucune optimisation n'a été appliquée depuis le démarrage de l'application. Pour revenir en arrière, utilisez les options d'alimentation du système.".to_string()
        })?;

    let mut adapter = state
        .adapter
        .lock()
        .map_err(|_| "Verrou d'état irrécupérable.".to_string())?;
    let restored = match rollback_snapshot(&mut *adapter, &snapshot) {
        Ok(count) => count,
        Err(error) => {
            drop(adapter);
            let mut event = new_event("error", "rollback", platform);
            event.result = "failed".to_string();
            event.error = Some(error.clone());
            let _ = write_journal(&state.journal_dir, &[event]);
            return Err(error);
        }
    };
    drop(adapter);

    let events: Vec<Event> = snapshot
        .iter()
        .map(|entry| {
            let mut event = new_event("info", "rollback", platform);
            event.action_id = Some(entry.action_id.clone());
            event.key = Some(entry.key.clone());
            event.after = Some(entry.before.clone());
            event.result = "rolled_back".to_string();
            event
        })
        .collect();
    let journal_warning = write_journal(&state.journal_dir, &events);

    if let Ok(mut snapshot) = state.last_snapshot.lock() {
        *snapshot = None;
    }

    Ok(RollbackResultDto {
        restored,
        journal_warning,
    })
}

/// Journal lisible par l'interface, du plus récent au plus ancien.
#[tauri::command]
pub fn get_logs(state: State<'_, AppState>, limit: Option<usize>) -> Result<Vec<Event>, String> {
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    journal::read_events(&state.journal_dir, limit)
}
