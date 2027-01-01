#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use battery_core::engine::Adapter;
use battery_core::model::{BatteryInfo, Platform, PowerSource, SystemFacts};
use battery_core::telemetry;

const SUB_BUTTONS: &str = "7516b953-f754-43f6-8c6e-7b7d8c1b6c9e";
const SCREEN_SETTING: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b8e";
const SUB_SLEEP: &str = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da";
const SLEEP_SETTING: &str = "17aca2d5-bb37-402f-b4e4-6b3b4e7c0c3f";
const SUB_PROC: &str = "54533251-82be-4824-96c1-47b60b740d00";
const CPU_MIN_SETTING: &str = "be337238-0d82-4146-a960-4f3749d470c7";

const BALANCED_GUID: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const POWER_SAVER_GUID: &str = "a1841308-3541-4fab-961f-9477352acc93";
const HIGH_PERF_GUID: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

/// Délai pour les lectures de télémétrie (ne doit pas bloquer l'interface).
#[cfg(any(target_os = "windows", target_os = "macos"))]
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai pour les commandes de modification.
const ACTION_TIMEOUT: Duration = Duration::from_secs(15);

/// Exécute une commande avec délai ; la commande est tuée si elle dépasse `timeout`.
/// Les sorties sont petites (quelques Ko) : pas de risque de blocage sur les tubes.
fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program} : {error}"))?;

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) => {
                let mut stdout = String::new();
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    let _ = pipe.read_to_string(&mut stdout);
                }
                if let Some(mut pipe) = child.stderr.take() {
                    let _ = pipe.read_to_string(&mut stderr);
                }
                if !status.success() {
                    return Err(stderr.trim().to_string());
                }
                return Ok(stdout);
            }
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} : délai dépassé"));
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    run_with_timeout(program, args, ACTION_TIMEOUT)
}

fn read_dc_index(setting: &str, subgroup: &str) -> Result<Option<String>, String> {
    let output = run("powercfg", &["/query", "SCHEME_CURRENT", subgroup, setting])?;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Current DC Power Setting Index:") {
            let hex = rest.trim().trim_start_matches("0x");
            return match u32::from_str_radix(hex, 16) {
                Ok(value) => Ok(Some(value.to_string())),
                Err(_) => Ok(None),
            };
        }
    }
    Ok(None)
}

fn apply_dc_index(setting: &str, subgroup: &str, value: &str) -> Result<(), String> {
    run(
        "powercfg",
        &["/setdcvalueindex", "SCHEME_CURRENT", subgroup, setting, value],
    )
    .map(|_| ())
}

fn read_active_scheme_guid() -> Result<Option<String>, String> {
    let output = run("powercfg", &["/getactivescheme"])?;
    for line in output.lines() {
        if line.to_lowercase().contains("power scheme guid") {
            if let Some((_, after)) = line.split_once(':') {
                let token = after.split_whitespace().next().unwrap_or("");
                if token.len() == 36 && token.matches('-').count() == 4 {
                    return Ok(Some(token.to_string()));
                }
            }
        }
    }
    Ok(None)
}

fn scheme_name(guid: &str) -> Option<&'static str> {
    match guid.to_lowercase().as_str() {
        value if value == BALANCED_GUID => Some("balanced"),
        value if value == POWER_SAVER_GUID => Some("power_saver"),
        value if value == HIGH_PERF_GUID => Some("high_performance"),
        _ => None,
    }
}

fn find_scheme_guid(fragment: &str) -> Result<Option<String>, String> {
    let output = run("powercfg", &["/list"])?;
    for line in output.lines() {
        if line.to_lowercase().contains(&fragment.to_lowercase()) {
            for token in line.split_whitespace() {
                if token.len() == 36 && token.matches('-').count() == 4 {
                    return Ok(Some(token.to_string()));
                }
            }
        }
    }
    Ok(None)
}

fn restore_power_scheme(value: &str) -> Result<(), String> {
    let guid = match value.to_lowercase().as_str() {
        "power_saver" => POWER_SAVER_GUID,
        "balanced" => BALANCED_GUID,
        "high_performance" => HIGH_PERF_GUID,
        other => return Err(format!("Schéma d'alimentation inconnu : {other}")),
    };
    run("powercfg", &["/setactive", guid]).map(|_| ())
}

pub struct WindowsAdapter;

impl Adapter for WindowsAdapter {
    fn read_setting(&mut self, _action_id: &str, key: &str) -> Result<Option<String>, String> {
        match key {
            "power_scheme" => Ok(
                read_active_scheme_guid()?
                    .and_then(|guid| scheme_name(&guid).map(|name| name.to_string())),
            ),
            "screen_off_seconds" => read_dc_index(SCREEN_SETTING, SUB_BUTTONS),
            "sleep_seconds" => read_dc_index(SLEEP_SETTING, SUB_SLEEP),
            "cpu_min_percent" => read_dc_index(CPU_MIN_SETTING, SUB_PROC),
            _ => Ok(None),
        }
    }

    fn apply_setting(&mut self, _action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match key {
            "power_scheme" if value == "power_saver" => {
                let guid = find_scheme_guid("power saver")?
                    .unwrap_or_else(|| POWER_SAVER_GUID.to_string());
                run("powercfg", &["/setactive", &guid]).map(|_| ())
            }
            "screen_off_seconds" => apply_dc_index(SCREEN_SETTING, SUB_BUTTONS, value),
            "sleep_seconds" => apply_dc_index(SLEEP_SETTING, SUB_SLEEP, value),
            "cpu_min_percent" => apply_dc_index(CPU_MIN_SETTING, SUB_PROC, value),
            _ => Err("Réglage non pris en charge sur Windows".to_string()),
        }
    }

    fn restore_setting(&mut self, _action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match key {
            "power_scheme" => restore_power_scheme(value),
            "screen_off_seconds" => apply_dc_index(SCREEN_SETTING, SUB_BUTTONS, value),
            "sleep_seconds" => apply_dc_index(SLEEP_SETTING, SUB_SLEEP, value),
            "cpu_min_percent" => apply_dc_index(CPU_MIN_SETTING, SUB_PROC, value),
            _ => Err("Réglage non pris en charge sur Windows".to_string()),
        }
    }
}

fn read_pm_setting(name: &str) -> Result<Option<String>, String> {
    let output = run("pmset", &["-g"])?;
    for line in output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && parts[0] == name {
            let minutes: u32 = parts[1].parse().unwrap_or(0);
            return Ok(Some((minutes * 60).to_string()));
        }
    }
    Ok(None)
}

fn apply_pm_setting(name: &str, seconds: &str) -> Result<(), String> {
    let value: u32 = seconds.parse().map_err(|_| "Valeur invalide".to_string())?;
    let minutes = (value + 59) / 60;
    run("pmset", &["-a", name, &minutes.to_string()]).map(|_| ())
}

pub struct MacOsAdapter;

impl Adapter for MacOsAdapter {
    fn read_setting(&mut self, _action_id: &str, key: &str) -> Result<Option<String>, String> {
        match key {
            "screen_off_seconds" => read_pm_setting("displaysleep"),
            "sleep_seconds" => read_pm_setting("sleep"),
            _ => Ok(None),
        }
    }

    fn apply_setting(&mut self, _action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match key {
            "screen_off_seconds" => apply_pm_setting("displaysleep", value),
            "sleep_seconds" => apply_pm_setting("sleep", value),
            _ => Err("Réglage non pris en charge sur macOS".to_string()),
        }
    }

    fn restore_setting(&mut self, _action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match key {
            "screen_off_seconds" => apply_pm_setting("displaysleep", value),
            "sleep_seconds" => apply_pm_setting("sleep", value),
            _ => Err("Réglage non pris en charge sur macOS".to_string()),
        }
    }
}

pub struct UnsupportedAdapter;

impl Adapter for UnsupportedAdapter {
    fn read_setting(&mut self, _action_id: &str, _key: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn apply_setting(&mut self, _action_id: &str, _key: &str, _value: &str) -> Result<(), String> {
        Err("Plateforme non prise en charge par cette version".to_string())
    }

    fn restore_setting(&mut self, _action_id: &str, _key: &str, _value: &str) -> Result<(), String> {
        Err("Plateforme non prise en charge par cette version".to_string())
    }
}

pub enum CurrentAdapter {
    Windows(WindowsAdapter),
    MacOs(MacOsAdapter),
    Unsupported(UnsupportedAdapter),
}

impl CurrentAdapter {
    pub fn new() -> Self {
        if cfg!(target_os = "windows") {
            CurrentAdapter::Windows(WindowsAdapter)
        } else if cfg!(target_os = "macos") {
            CurrentAdapter::MacOs(MacOsAdapter)
        } else {
            CurrentAdapter::Unsupported(UnsupportedAdapter)
        }
    }
}

impl Adapter for CurrentAdapter {
    fn read_setting(&mut self, action_id: &str, key: &str) -> Result<Option<String>, String> {
        match self {
            CurrentAdapter::Windows(adapter) => adapter.read_setting(action_id, key),
            CurrentAdapter::MacOs(adapter) => adapter.read_setting(action_id, key),
            CurrentAdapter::Unsupported(adapter) => adapter.read_setting(action_id, key),
        }
    }

    fn apply_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match self {
            CurrentAdapter::Windows(adapter) => adapter.apply_setting(action_id, key, value),
            CurrentAdapter::MacOs(adapter) => adapter.apply_setting(action_id, key, value),
            CurrentAdapter::Unsupported(adapter) => adapter.apply_setting(action_id, key, value),
        }
    }

    fn restore_setting(&mut self, action_id: &str, key: &str, value: &str) -> Result<(), String> {
        match self {
            CurrentAdapter::Windows(adapter) => adapter.restore_setting(action_id, key, value),
            CurrentAdapter::MacOs(adapter) => adapter.restore_setting(action_id, key, value),
            CurrentAdapter::Unsupported(adapter) => adapter.restore_setting(action_id, key, value),
        }
    }
}

#[cfg(target_os = "windows")]
/// Script PowerShell lecture seule : une paire `clé=valeur` par ligne.
const WINDOWS_PROBE: &str = "$ErrorActionPreference='SilentlyContinue'; \
$b = Get-CimInstance Win32_Battery | Select-Object -First 1; \
if ($null -eq $b) { exit 0 }; \
'Present=1'; \
\"Charge=$($b.EstimatedChargeRemaining)\"; \
$f = Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1; \
if ($f) { \"Full=$($f.FullChargedCapacity)\" }; \
$s = Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData | Select-Object -First 1; \
if ($s) { \"Design=$($s.DesignedCapacity)\" }; \
$p = Get-CimInstance -Namespace root/wmi -ClassName BatteryStatus | Select-Object -First 1; \
if ($p) { \"PowerOnline=$($p.PowerOnline)\" }";

#[cfg(target_os = "windows")]
fn probe_battery() -> (Option<BatteryInfo>, PowerSource) {
    let probe = run_with_timeout(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", WINDOWS_PROBE],
        PROBE_TIMEOUT,
    );
    match probe.ok().and_then(|output| telemetry::parse_windows(&output)) {
        Some((battery, power)) => (Some(battery), power),
        None => (None, PowerSource::Unknown),
    }
}

#[cfg(target_os = "macos")]
fn probe_battery() -> (Option<BatteryInfo>, PowerSource) {
    let battery = run_with_timeout("ioreg", &["-rn", "AppleSmartBattery"], PROBE_TIMEOUT)
        .ok()
        .and_then(|output| telemetry::parse_macos_ioreg(&output));
    let power = run_with_timeout("pmset", &["-g", "batt"], PROBE_TIMEOUT)
        .map(|output| telemetry::parse_macos_power(&output))
        .unwrap_or(PowerSource::Unknown);
    (battery, power)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn probe_battery() -> (Option<BatteryInfo>, PowerSource) {
    let root = Path::new("/sys/class/power_supply");
    let mut battery = None;
    let mut power = PowerSource::Unknown;
    let Ok(entries) = fs::read_dir(root) else {
        return (None, power);
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|entry| entry.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in &paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let read = |file: &str| fs::read_to_string(path.join(file)).ok();
        if battery.is_none() && name.starts_with("BAT") {
            let capacity = read("capacity");
            // Énergie si disponible, sinon charge : numérateur et dénominateur de même famille.
            let (full, design) = match read("energy_full") {
                Some(full) => (Some(full), read("energy_full_design")),
                None => (read("charge_full"), read("charge_full_design")),
            };
            battery = Some(telemetry::parse_sysfs(
                capacity.as_deref(),
                full.as_deref(),
                design.as_deref(),
            ));
        }
        if power == PowerSource::Unknown && (name.starts_with("AC") || name.starts_with("ADP")) {
            power = telemetry::parse_sysfs_power(read("online").as_deref());
        }
    }
    (battery, power)
}

/// Collecte les faits du système. Une batterie absente ou une télémétrie
/// indisponible donnent `battery: None` : aucun plan n'est alors proposé.
pub fn gather_facts() -> SystemFacts {
    #[cfg(target_os = "windows")]
    let platform = Platform::Windows;
    #[cfg(target_os = "macos")]
    let platform = Platform::MacOs;
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let platform = Platform::Linux;

    let power_scheme = if platform == Platform::Windows {
        read_active_scheme_guid()
            .ok()
            .flatten()
            .and_then(|guid| scheme_name(&guid).map(|name| name.to_string()))
    } else {
        None
    };

    let (battery, power_source) = probe_battery();
    SystemFacts {
        platform,
        power_source,
        battery,
        power_scheme,
        cpu_governor: None,
    }
}

/// Identifiant de plateforme sans lancer de sonde.
pub fn current_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}
