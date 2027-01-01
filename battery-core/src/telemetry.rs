//! Lecture seule de la télémétrie batterie : parseurs purs, sans appel système.
//!
//! Les appels système (PowerShell, ioreg, pmset, /sys) sont faits par les
//! adaptateurs Tauri ; ce module ne fait que interpréter leur sortie texte.
//! Toute valeur absente ou invalide devient `None` : rien n'est inventé.
//!
//! Unités : les capacités sont conservées dans l'unité de la source (mWh,
//! mAh, µWh). Seul le ratio `full / design` est utilisé pour la santé, donc
//! l'unité n'a pas d'influence tant que numérateur et dénominateur coïncident.

use crate::model::{BatteryInfo, PowerSource};

/// Valeur `key=value` d'une sortie ligne à ligne (format produit par le script Windows).
fn kv<'a>(output: &'a str, key: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (name, value) = line.trim().split_once('=')?;
        (name.trim() == key).then(|| value.trim())
    })
}

fn parse_positive(value: Option<&str>) -> Option<f64> {
    let number: f64 = value?.trim().parse().ok()?;
    (number.is_finite() && number > 0.0).then_some(number)
}

fn parse_percent(value: Option<&str>) -> Option<u8> {
    let number: u16 = value?.trim().parse().ok()?;
    (number <= 100).then_some(number as u8)
}

fn ratio_percent(current: f64, max: f64) -> Option<u8> {
    if max <= 0.0 || current < 0.0 {
        return None;
    }
    let percent = (current / max) * 100.0;
    (percent <= 100.0 + f64::EPSILON).then(|| percent.round().min(100.0) as u8)
}

/// Sortie du script PowerShell Windows, une paire `clé=valeur` par ligne :
/// `Present=1`, `Charge=<0-100>`, `Full=<mWh>`, `Design=<mWh>`, `PowerOnline=True|False`.
/// Sans `Present=1`, aucune batterie n'est signalée.
pub fn parse_windows(output: &str) -> Option<(BatteryInfo, PowerSource)> {
    if kv(output, "Present") != Some("1") {
        return None;
    }
    let capacity_percent = parse_percent(kv(output, "Charge"));
    let full = parse_positive(kv(output, "Full"));
    let design = parse_positive(kv(output, "Design"));
    let power = match kv(output, "PowerOnline") {
        Some(value) if value.eq_ignore_ascii_case("true") => PowerSource::Ac,
        Some(value) if value.eq_ignore_ascii_case("false") => PowerSource::Battery,
        _ => PowerSource::Unknown,
    };
    Some((
        BatteryInfo {
            present: true,
            capacity_percent,
            design_capacity_wh: design,
            full_capacity_wh: full,
        },
        power,
    ))
}

/// Extrait la valeur numérique de `"Clé" = 123` dans la sortie de `ioreg`.
fn ioreg_number(output: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\" = ");
    output.lines().find_map(|line| {
        let start = line.find(&needle)? + needle.len();
        let digits: String = line[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        digits.parse::<f64>().ok()
    })
}

/// Sortie de `ioreg -rn AppleSmartBattery`.
/// Santé : `AppleRawMaxCapacity` (mAh réels) si présent, sinon `MaxCapacity`,
/// rapporté à `DesignCapacity`. Charge : `CurrentCapacity / MaxCapacity`.
pub fn parse_macos_ioreg(output: &str) -> Option<BatteryInfo> {
    if output.contains("\"BatteryInstalled\" = No") {
        return None;
    }
    let design = ioreg_number(output, "DesignCapacity").filter(|v| *v > 0.0);
    let max = ioreg_number(output, "MaxCapacity").filter(|v| *v > 0.0);
    let raw_max = ioreg_number(output, "AppleRawMaxCapacity").filter(|v| *v > 0.0);
    let current = ioreg_number(output, "CurrentCapacity");

    if design.is_none() && max.is_none() && current.is_none() {
        return None;
    }

    let capacity_percent = match (current, max) {
        (Some(current), Some(max)) => ratio_percent(current, max),
        _ => None,
    };
    Some(BatteryInfo {
        present: true,
        capacity_percent,
        design_capacity_wh: design,
        full_capacity_wh: raw_max.or(max),
    })
}

/// Sortie de `pmset -g batt` : la première ligne indique la source.
pub fn parse_macos_power(output: &str) -> PowerSource {
    if output.contains("'AC Power'") {
        PowerSource::Ac
    } else if output.contains("'Battery Power'") {
        PowerSource::Battery
    } else {
        PowerSource::Unknown
    }
}

/// Fichiers de `/sys/class/power_supply/BAT*`. Les valeurs `energy_*` (µWh)
/// ou `charge_*` (µAh) sont acceptées ; le dossier existant prouve la présence.
pub fn parse_sysfs(
    capacity: Option<&str>,
    full: Option<&str>,
    design: Option<&str>,
) -> BatteryInfo {
    BatteryInfo {
        present: true,
        capacity_percent: parse_percent(capacity),
        design_capacity_wh: parse_positive(design),
        full_capacity_wh: parse_positive(full),
    }
}

/// Fichier `online` de `/sys/class/power_supply/AC*` (ou `ADP*`).
pub fn parse_sysfs_power(online: Option<&str>) -> PowerSource {
    match online.map(str::trim) {
        Some("1") => PowerSource::Ac,
        Some("0") => PowerSource::Battery,
        _ => PowerSource::Unknown,
    }
}
