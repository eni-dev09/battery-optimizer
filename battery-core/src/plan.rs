use crate::model::{Action, Plan, Platform, RiskLevel, Setting, SystemFacts};

/// Construit le plan automatique.
///
/// Seules les actions réellement prises en charge par l'adaptateur de la
/// plateforme figurent dans le plan. Wi-Fi, Bluetooth et multimédia ont été
/// retirés : aucun mécanisme fiable et réversible n'est implémenté (voir README).
/// Linux n'a pas encore d'adaptateur d'action : le plan y est vide.
pub fn build_plan(facts: &SystemFacts) -> Plan {
    let mut actions: Vec<Action> = Vec::new();

    let battery_present = facts
        .battery
        .as_ref()
        .map(|battery| battery.present)
        .unwrap_or(false);

    if !battery_present {
        return Plan { actions };
    }

    match facts.platform {
        Platform::Windows => {
            let is_saver = facts.power_scheme.as_deref() == Some("power_saver");
            if !is_saver {
                actions.push(Action {
                    id: "power-scheme".to_string(),
                    title: "Passer au schéma d'alimentation Économie".to_string(),
                    description: "Active le profil Économie d'énergie, le plus efficace pour l'autonomie (réversible).".to_string(),
                    risk: RiskLevel::Moderate,
                    reversible: true,
                    settings: vec![Setting {
                        key: "power_scheme".to_string(),
                        value: "power_saver".to_string(),
                        revert: "balanced".to_string(),
                    }],
                });
            }
            actions.push(screen_action());
            actions.push(sleep_action());
            actions.push(cpu_action());
        }
        Platform::MacOs => {
            actions.push(screen_action());
            actions.push(sleep_action());
        }
        Platform::Linux => {}
    }

    Plan { actions }
}

fn screen_action() -> Action {
    Action {
        id: "screen-timeout".to_string(),
        title: "Éteindre l'écran après 5 min (batterie)".to_string(),
        description: "Réduit la consommation de l'écran sans risque pour l'application (réversible).".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "screen_off_seconds".to_string(),
            value: "300".to_string(),
            revert: "0".to_string(),
        }],
    }
}

fn sleep_action() -> Action {
    Action {
        id: "sleep-timeout".to_string(),
        title: "Veille après 10 min (batterie)".to_string(),
        description: "Met l'ordinateur en veille après 10 minutes sur batterie (réversible).".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "sleep_seconds".to_string(),
            value: "600".to_string(),
            revert: "0".to_string(),
        }],
    }
}

fn cpu_action() -> Action {
    Action {
        id: "cpu-min".to_string(),
        title: "Plancher de performance processeur".to_string(),
        description: "Limite le plancher de performance sur batterie pour réduire la consommation (réversible).".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "cpu_min_percent".to_string(),
            value: "5".to_string(),
            revert: "100".to_string(),
        }],
    }
}
