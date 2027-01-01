use std::collections::HashMap;

use battery_core::engine::{apply_plan, rollback_snapshot, Adapter, Entry};
use battery_core::model::{Action, BatteryInfo, Plan, Platform, PowerSource, RiskLevel, Setting, SystemFacts};
use battery_core::plan::build_plan;
use battery_core::safety::{validate_action, validate_plan};

fn facts(platform: Platform, scheme: Option<&str>, battery_present: bool) -> SystemFacts {
    SystemFacts {
        platform,
        power_source: PowerSource::Battery,
        battery: Some(BatteryInfo {
            present: battery_present,
            capacity_percent: Some(80),
            design_capacity_wh: Some(50.0),
            full_capacity_wh: Some(45.0),
        }),
        power_scheme: scheme.map(|value| value.to_string()),
        cpu_governor: None,
    }
}

struct MockAdapter {
    state: HashMap<String, String>,
}

impl MockAdapter {
    fn new(state: HashMap<String, String>) -> Self {
        Self { state }
    }

    fn key(action_id: &str, key: &str) -> String {
        format!("{}/{}", action_id, key)
    }
}

impl Adapter for MockAdapter {
    fn read_setting(&mut self, action_id: &str, key: &str) -> Result<Option<String>, String> {
        Ok(self.state.get(&Self::key(action_id, key)).cloned())
    }

    fn apply_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        self.state.insert(Self::key(action_id, key), value.to_string());
        Ok(())
    }

    fn restore_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        self.state.insert(Self::key(action_id, key), value.to_string());
        Ok(())
    }
}

struct FailingAdapter {
    state: HashMap<String, String>,
    fail_full_key: String,
    restored: Vec<String>,
}

impl Adapter for FailingAdapter {
    fn read_setting(&mut self, action_id: &str, key: &str) -> Result<Option<String>, String> {
        Ok(self.state.get(&format!("{}/{}", action_id, key)).cloned())
    }

    fn apply_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        let full = format!("{}/{}", action_id, key);
        if full == self.fail_full_key {
            return Err("échec simulé".to_string());
        }
        self.state.insert(full, value.to_string());
        Ok(())
    }

    fn restore_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        let full = format!("{}/{}", action_id, key);
        self.state.insert(full.clone(), value.to_string());
        self.restored.push(full);
        Ok(())
    }
}

fn seed_state(plan: &Plan) -> HashMap<String, String> {
    let mut state = HashMap::new();
    for action in &plan.actions {
        for setting in &action.settings {
            state.insert(MockAdapter::key(&action.id, &setting.key), setting.revert.clone());
        }
    }
    state
}

#[test]
fn plan_is_non_empty_when_battery_present() {
    let plan = build_plan(&facts(Platform::Windows, Some("balanced"), true));
    assert!(!plan.is_empty());
    assert!(plan.actions.iter().any(|action| action.id == "screen-timeout"));
    assert!(plan.actions.iter().any(|action| action.id == "power-scheme"));
}

#[test]
fn plan_is_empty_without_battery() {
    let plan = build_plan(&facts(Platform::Linux, None, false));
    assert!(plan.is_empty());
}

#[test]
fn plan_skips_scheme_when_already_power_saver() {
    let plan = build_plan(&facts(Platform::Windows, Some("power_saver"), true));
    assert!(!plan.actions.iter().any(|action| action.id == "power-scheme"));
    assert!(plan.actions.iter().any(|action| action.id == "screen-timeout"));
}

#[test]
fn rejects_dangerous_key() {
    let action = Action {
        id: "bad".to_string(),
        title: "Bad".to_string(),
        description: "Bad".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "bios".to_string(),
            value: "1".to_string(),
            revert: "0".to_string(),
        }],
    };
    assert!(validate_action(&action).is_err());
}

#[test]
fn rejects_non_reversible_action() {
    let action = Action {
        id: "bad".to_string(),
        title: "Bad".to_string(),
        description: "Bad".to_string(),
        risk: RiskLevel::Safe,
        reversible: false,
        settings: vec![Setting {
            key: "screen_off_seconds".to_string(),
            value: "300".to_string(),
            revert: "0".to_string(),
        }],
    };
    assert!(validate_action(&action).is_err());
}

#[test]
fn rejects_unknown_key() {
    let action = Action {
        id: "bad".to_string(),
        title: "Bad".to_string(),
        description: "Bad".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "unknown_thing".to_string(),
            value: "1".to_string(),
            revert: "0".to_string(),
        }],
    };
    assert!(validate_action(&action).is_err());
}

#[test]
fn built_plan_is_valid() {
    let plan = build_plan(&facts(Platform::Windows, Some("balanced"), true));
    assert!(validate_plan(&plan).is_ok());
}

#[test]
fn apply_changes_values() {
    let plan = build_plan(&facts(Platform::Windows, Some("balanced"), true));
    let mut adapter = MockAdapter::new(seed_state(&plan));

    let report = apply_plan(&mut adapter, &plan).expect("apply should succeed");
    assert!(report.applied_count() > 0);
    assert!(!report.has_failures());

    assert_ne!(
        adapter.state.get(&MockAdapter::key("screen-timeout", "screen_off_seconds")),
        Some(&"0".to_string())
    );
}

#[test]
fn rollback_restores_original_values() {
    let plan = build_plan(&facts(Platform::Windows, Some("balanced"), true));
    let mut adapter = MockAdapter::new(seed_state(&plan));

    let report = apply_plan(&mut adapter, &plan).expect("apply should succeed");
    let snapshot = report.snapshot.clone();
    assert!(!snapshot.is_empty());

    let restored = rollback_snapshot(&mut adapter, &snapshot).expect("rollback should succeed");
    assert_eq!(restored, snapshot.len());

    assert_eq!(
        adapter.state.get(&MockAdapter::key("screen-timeout", "screen_off_seconds")).map(String::as_str),
        Some("0")
    );
    assert_eq!(
        adapter.state.get(&MockAdapter::key("sleep-timeout", "sleep_seconds")).map(String::as_str),
        Some("0")
    );
}

#[test]
fn second_apply_is_idempotent() {
    let plan = build_plan(&facts(Platform::Windows, Some("balanced"), true));
    let mut adapter = MockAdapter::new(seed_state(&plan));

    let first = apply_plan(&mut adapter, &plan).expect("first apply should succeed");
    assert!(first.applied_count() > 0);
    let after_first = adapter.state.clone();

    let second = apply_plan(&mut adapter, &plan).expect("second apply should succeed");
    assert!(second
        .entries
        .iter()
        .all(|entry| matches!(entry, Entry::Skipped { .. })));
    assert_eq!(adapter.state, after_first);
}

#[test]
fn apply_failure_rolls_back_previous_changes() {
    let plan = Plan {
        actions: vec![Action {
            id: "a".to_string(),
            title: "A".to_string(),
            description: "A".to_string(),
            risk: RiskLevel::Safe,
            reversible: true,
            settings: vec![
                Setting {
                    key: "screen_off_seconds".to_string(),
                    value: "new1".to_string(),
                    revert: "old1".to_string(),
                },
                Setting {
                    key: "sleep_seconds".to_string(),
                    value: "new2".to_string(),
                    revert: "old2".to_string(),
                },
            ],
        }],
    };

    let mut adapter = FailingAdapter {
        state: HashMap::new(),
        fail_full_key: "a/sleep_seconds".to_string(),
        restored: Vec::new(),
    };
    adapter.state.insert("a/screen_off_seconds".to_string(), "old1".to_string());
    adapter.state.insert("a/sleep_seconds".to_string(), "old2".to_string());

    let result = apply_plan(&mut adapter, &plan);
    assert!(result.is_err());
    assert_eq!(
        adapter.state.get("a/screen_off_seconds").map(String::as_str),
        Some("old1")
    );
    assert!(adapter.restored.contains(&"a/screen_off_seconds".to_string()));
}