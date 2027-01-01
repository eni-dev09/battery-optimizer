use battery_core::model::{Action, Platform, PowerSource, RiskLevel, Setting, SystemFacts, BatteryInfo};
use battery_core::plan::build_plan;
use battery_core::safety::{is_safe_key, validate_action};
use battery_core::telemetry::{
    parse_macos_ioreg, parse_macos_power, parse_sysfs, parse_sysfs_power, parse_windows,
};

const WINDOWS_OK: &str = "Present=1\nCharge=81\nFull=45210\nDesign=50000\nPowerOnline=False\n";

#[test]
fn windows_fixture_parses_charge_health_and_power() {
    let (battery, power) = parse_windows(WINDOWS_OK).expect("battery present");
    assert!(battery.present);
    assert_eq!(battery.capacity_percent, Some(81));
    assert_eq!(battery.health_percent(), Some(90));
    assert_eq!(power, PowerSource::Battery);
}

#[test]
fn windows_without_present_line_reports_no_battery() {
    assert!(parse_windows("Charge=50\nFull=1\nDesign=2\n").is_none());
    assert!(parse_windows("").is_none());
}

#[test]
fn windows_missing_fields_become_none_not_zero() {
    let (battery, power) = parse_windows("Present=1\n").expect("battery present");
    assert_eq!(battery.capacity_percent, None);
    assert_eq!(battery.health_percent(), None);
    assert_eq!(power, PowerSource::Unknown);
}

#[test]
fn windows_invalid_values_are_rejected() {
    let output = "Present=1\nCharge=150\nFull=abc\nDesign=-5\nPowerOnline=maybe\n";
    let (battery, power) = parse_windows(output).expect("battery present");
    assert_eq!(battery.capacity_percent, None);
    assert_eq!(battery.health_percent(), None);
    assert_eq!(power, PowerSource::Unknown);
}

#[test]
fn windows_ac_power_is_detected() {
    let (_, power) = parse_windows("Present=1\nCharge=100\nPowerOnline=True\n").unwrap();
    assert_eq!(power, PowerSource::Ac);
}

const IOREG_OK: &str = r#"
    | |   "BatteryInstalled" = Yes
    | |   "CurrentCapacity" = 4000
    | |   "MaxCapacity" = 5000
    | |   "AppleRawMaxCapacity" = 4600
    | |   "DesignCapacity" = 5200
"#;

#[test]
fn macos_fixture_prefers_raw_max_capacity_for_health() {
    let battery = parse_macos_ioreg(IOREG_OK).expect("battery present");
    assert_eq!(battery.capacity_percent, Some(80));
    assert_eq!(battery.health_percent(), Some(88));
}

#[test]
fn macos_falls_back_to_max_capacity_when_raw_missing() {
    let output = "\"CurrentCapacity\" = 50\n\"MaxCapacity\" = 100\n\"DesignCapacity\" = 100\n";
    let battery = parse_macos_ioreg(output).expect("battery present");
    assert_eq!(battery.capacity_percent, Some(50));
    assert_eq!(battery.health_percent(), Some(100));
}

#[test]
fn macos_not_installed_or_empty_is_none() {
    assert!(parse_macos_ioreg("\"BatteryInstalled\" = No\n").is_none());
    assert!(parse_macos_ioreg("").is_none());
}

#[test]
fn macos_missing_design_keeps_health_none() {
    let output = "\"CurrentCapacity\" = 4000\n\"MaxCapacity\" = 5000\n";
    let battery = parse_macos_ioreg(output).expect("battery present");
    assert_eq!(battery.capacity_percent, Some(80));
    assert_eq!(battery.health_percent(), None);
}

#[test]
fn macos_power_source_from_pmset() {
    let ac = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged";
    let bat = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t60%; discharging";
    assert_eq!(parse_macos_power(ac), PowerSource::Ac);
    assert_eq!(parse_macos_power(bat), PowerSource::Battery);
    assert_eq!(parse_macos_power("garbage"), PowerSource::Unknown);
}

#[test]
fn linux_fixture_parses_energy_files() {
    let battery = parse_sysfs(Some("72\n"), Some("40000000\n"), Some("50000000\n"));
    assert!(battery.present);
    assert_eq!(battery.capacity_percent, Some(72));
    assert_eq!(battery.health_percent(), Some(80));
}

#[test]
fn linux_missing_or_invalid_files_are_none() {
    let battery = parse_sysfs(None, Some("0"), Some("not-a-number"));
    assert!(battery.present);
    assert_eq!(battery.capacity_percent, None);
    assert_eq!(battery.health_percent(), None);

    let bad_capacity = parse_sysfs(Some("120"), None, None);
    assert_eq!(bad_capacity.capacity_percent, None);
}

#[test]
fn linux_ac_online_file() {
    assert_eq!(parse_sysfs_power(Some("1\n")), PowerSource::Ac);
    assert_eq!(parse_sysfs_power(Some("0\n")), PowerSource::Battery);
    assert_eq!(parse_sysfs_power(None), PowerSource::Unknown);
}

#[test]
fn health_is_clamped_and_none_without_design() {
    let over = BatteryInfo {
        present: true,
        capacity_percent: None,
        design_capacity_wh: Some(10.0),
        full_capacity_wh: Some(30.0),
    };
    assert_eq!(over.health_percent(), Some(100));
    let no_design = BatteryInfo {
        present: true,
        capacity_percent: None,
        design_capacity_wh: None,
        full_capacity_wh: Some(30.0),
    };
    assert_eq!(no_design.health_percent(), None);
}

fn facts(platform: Platform) -> SystemFacts {
    SystemFacts {
        platform,
        power_source: PowerSource::Battery,
        battery: Some(BatteryInfo {
            present: true,
            capacity_percent: None,
            design_capacity_wh: None,
            full_capacity_wh: None,
        }),
        power_scheme: None,
        cpu_governor: None,
    }
}

#[test]
fn wifi_bluetooth_multimedia_are_not_in_any_plan() {
    for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
        let plan = build_plan(&facts(platform));
        for action in &plan.actions {
            for setting in &action.settings {
                assert!(
                    !matches!(
                        setting.key.as_str(),
                        "wifi_power_save" | "multimedia_power_save" | "bluetooth_disabled"
                    ),
                    "unsupported key in plan for {platform:?}: {}",
                    setting.key
                );
            }
        }
    }
    assert!(!is_safe_key("wifi_power_save"));
    assert!(!is_safe_key("bluetooth_disabled"));
    assert!(!is_safe_key("multimedia_power_save"));
}

#[test]
fn cpu_floor_only_planned_on_windows() {
    assert!(build_plan(&facts(Platform::Windows))
        .actions
        .iter()
        .any(|a| a.id == "cpu-min"));
    assert!(!build_plan(&facts(Platform::MacOs))
        .actions
        .iter()
        .any(|a| a.id == "cpu-min"));
}

#[test]
fn linux_plan_is_empty_until_an_adapter_exists() {
    assert!(build_plan(&facts(Platform::Linux)).is_empty());
}

#[test]
fn unsupported_removed_key_is_rejected_by_validation() {
    let action = Action {
        id: "x".to_string(),
        title: "x".to_string(),
        description: "x".to_string(),
        risk: RiskLevel::Safe,
        reversible: true,
        settings: vec![Setting {
            key: "wifi_power_save".to_string(),
            value: "1".to_string(),
            revert: "0".to_string(),
        }],
    };
    assert!(validate_action(&action).is_err());
}
