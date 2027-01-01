use crate::model::{Action, Plan};

/// Clés prises en charge par au moins un adaptateur. Wi-Fi, Bluetooth et
/// multimédia sont volontairement absents : non pris en charge.
pub const SAFE_KEYS: &[&str] = &[
    "screen_off_seconds",
    "sleep_seconds",
    "cpu_min_percent",
    "power_scheme",
];

pub const DANGEROUS_KEYS: &[&str] = &[
    "bios",
    "firmware",
    "undervolt",
    "overclock",
    "service_critical",
    "bootloader",
];

pub fn is_safe_key(key: &str) -> bool {
    SAFE_KEYS.contains(&key)
}

pub fn is_dangerous_key(key: &str) -> bool {
    DANGEROUS_KEYS.contains(&key)
}

pub fn validate_action(action: &Action) -> Result<(), String> {
    if action.settings.is_empty() {
        return Err("L'action ne contient aucun réglage.".to_string());
    }
    if !action.reversible {
        return Err(format!(
            "Action non réversible refusée par sécurité : {}",
            action.id
        ));
    }
    for setting in &action.settings {
        if is_dangerous_key(&setting.key) {
            return Err(format!("Réglage dangereux interdit : {}", setting.key));
        }
        if !is_safe_key(&setting.key) {
            return Err(format!("Réglage non autorisé : {}", setting.key));
        }
    }
    Ok(())
}

pub fn validate_plan(plan: &Plan) -> Result<(), String> {
    for action in &plan.actions {
        validate_action(action)?;
    }
    Ok(())
}