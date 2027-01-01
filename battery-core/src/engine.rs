use crate::model::Plan;

pub trait Adapter {
    fn read_setting(&mut self, action_id: &str, key: &str) -> Result<Option<String>, String>;
    fn apply_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String>;
    fn restore_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct SnapshotEntry {
    pub action_id: String,
    pub key: String,
    pub before: String,
}

#[derive(Debug, Clone)]
pub enum Entry {
    Applied { action_id: String, key: String },
    Skipped { action_id: String, key: String, reason: String },
    Failed { action_id: String, key: String, error: String },
    RolledBack { action_id: String, key: String },
}

#[derive(Debug, Default)]
pub struct ApplyReport {
    pub entries: Vec<Entry>,
    pub snapshot: Vec<SnapshotEntry>,
}

impl ApplyReport {
    pub fn applied_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| matches!(entry, Entry::Applied { .. }))
            .count()
    }

    pub fn has_failures(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry, Entry::Failed { .. }))
    }
}

pub fn apply_plan(adapter: &mut dyn Adapter, plan: &Plan) -> Result<ApplyReport, String> {
    let mut snapshot: Vec<SnapshotEntry> = Vec::new();
    let mut report = ApplyReport::default();

    for action in &plan.actions {
        for setting in &action.settings {
            let before = match adapter.read_setting(&action.id, &setting.key) {
                Ok(Some(value)) => value,
                Ok(None) => {
                    report.entries.push(Entry::Skipped {
                        action_id: action.id.clone(),
                        key: setting.key.clone(),
                        reason: "État actuel non lisible".to_string(),
                    });
                    continue;
                }
                Err(error) => {
                    report.entries.push(Entry::Skipped {
                        action_id: action.id.clone(),
                        key: setting.key.clone(),
                        reason: error,
                    });
                    continue;
                }
            };

            if before == setting.value {
                report.entries.push(Entry::Skipped {
                    action_id: action.id.clone(),
                    key: setting.key.clone(),
                    reason: "Déjà à la valeur cible".to_string(),
                });
                continue;
            }

            snapshot.push(SnapshotEntry {
                action_id: action.id.clone(),
                key: setting.key.clone(),
                before: before.clone(),
            });

            match adapter.apply_setting(&action.id, &setting.key, &setting.value) {
                Ok(()) => {
                    report.entries.push(Entry::Applied {
                        action_id: action.id.clone(),
                        key: setting.key.clone(),
                    });
                }
                Err(error) => {
                    let mut rollback_errors: Vec<String> = Vec::new();
                    for entry in snapshot.iter().rev() {
                        match adapter.restore_setting(&entry.action_id, &entry.key, &entry.before) {
                            Ok(()) => report.entries.push(Entry::RolledBack {
                                action_id: entry.action_id.clone(),
                                key: entry.key.clone(),
                            }),
                            Err(restore_error) => rollback_errors.push(format!(
                                "{}/{}: {}",
                                entry.action_id, entry.key, restore_error
                            )),
                        }
                    }
                    report.entries.push(Entry::Failed {
                        action_id: action.id.clone(),
                        key: setting.key.clone(),
                        error,
                    });

                    if rollback_errors.is_empty() {
                        return Err(
                            "Application interrompue ; toutes les modifications ont été annulées."
                                .to_string(),
                        );
                    }
                    return Err(format!(
                        "Application interrompue ; échec du rollback : {}",
                        rollback_errors.join("; ")
                    ));
                }
            }
        }
    }

    report.snapshot = snapshot;
    Ok(report)
}

pub fn rollback_snapshot(
    adapter: &mut dyn Adapter,
    snapshot: &[SnapshotEntry],
) -> Result<usize, String> {
    let mut restored = 0usize;
    for entry in snapshot.iter().rev() {
        adapter.restore_setting(&entry.action_id, &entry.key, &entry.before)?;
        restored += 1;
    }
    Ok(restored)
}