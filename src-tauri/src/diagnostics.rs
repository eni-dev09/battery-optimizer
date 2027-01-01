use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
#[cfg(target_os = "windows")]
use std::time::Instant;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize)]
pub struct PowerSchemeDto {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerValuesDto {
    pub display_ac_min: Option<u32>,
    pub display_dc_min: Option<u32>,
    pub sleep_ac_min: Option<u32>,
    pub sleep_dc_min: Option<u32>,
    pub cpu_min_ac: Option<u32>,
    pub cpu_max_ac: Option<u32>,
    pub cpu_min_dc: Option<u32>,
    pub cpu_max_dc: Option<u32>,
    pub boost_ac: Option<u32>,
    pub boost_dc: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatteryHardwareDto {
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub design_capacity_mwh: Option<u32>,
    pub full_charge_mwh: Option<u32>,
    pub health_percent: Option<u8>,
    pub cycle_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemDetailsDto {
    pub battery_present: bool,
    pub capacity_percent: Option<u8>,
    pub on_ac: Option<bool>,
    pub remaining_minutes: Option<u32>,
    pub battery_saver_active: bool,
    pub battery_hw: Option<BatteryHardwareDto>,
    pub active_scheme: Option<String>,
    pub active_scheme_guid: Option<String>,
    pub schemes: Vec<PowerSchemeDto>,
    pub current_values: PowerValuesDto,
    pub sleep_blockers: Vec<String>,
    pub is_elevated: bool,
    pub can_restore: bool,
    pub backup_scheme_name: Option<String>,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessInfoDto {
    pub name: String,
    pub count: u32,
    pub cpu_percent: f32,
    pub memory_mb: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveActivityDto {
    pub total_cpu_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u32,
    pub processes: Vec<ProcessInfoDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PowerBackup {
    scheme_guid: String,
    scheme_name: String,
    values: PowerValuesDto,
    saved_at: String,
}

#[derive(Serialize)]
struct JournalEntry<'a> {
    timestamp: String,
    level: &'a str,
    event: &'a str,
    platform: &'a str,
    action_id: Option<&'a str>,
    key: Option<&'a str>,
    before: Option<String>,
    after: Option<String>,
    result: &'a str,
    duration_ms: u64,
    error: Option<String>,
}

static BACKUP_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn backup_mutex() -> &'static Mutex<()> {
    BACKUP_LOCK.get_or_init(|| Mutex::new(()))
}

fn now_rfc3339_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn backup_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    let _ = fs::create_dir_all(&dir);
    Some(dir.join("power_backup.json"))
}

fn read_backup(app: &AppHandle) -> Option<PowerBackup> {
    let _guard = backup_mutex().lock().ok()?;
    let path = backup_path(app)?;
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_journal(
    app: &AppHandle,
    event: &str,
    action_id: Option<&str>,
    key: Option<&str>,
    before: Option<String>,
    after: Option<String>,
    result: &str,
    duration_ms: u64,
    error: Option<String>,
) {
    let Ok(dir) = app.path().app_data_dir() else {
        return;
    };
    let logs_dir = dir.join("logs");
    if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }
    let path = logs_dir.join("journal.jsonl");
    let level = if error.is_some() { "error" } else { "info" };
    let platform = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };

    let entry = JournalEntry {
        timestamp: now_rfc3339_utc(),
        level,
        event,
        platform,
        action_id,
        key,
        before,
        after,
        result,
        duration_ms,
        error,
    };

    if let Ok(line) = serde_json::to_string(&entry) {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(target_os = "windows")]
fn decode_cp850(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    bytes
        .iter()
        .map(|&b| match b {
            0x00..=0x7F => b as char,
            0x80 => 'Ç',
            0x81 => 'ü',
            0x82 => 'é',
            0x83 => 'â',
            0x84 => 'ä',
            0x85 => 'à',
            0x87 => 'ç',
            0x88 => 'ê',
            0x89 => 'ë',
            0x8A => 'è',
            0x8B => 'ï',
            0x8C => 'î',
            0x8E => 'Ä',
            0x90 => 'É',
            0x93 => 'ô',
            0x94 => 'ö',
            0x96 => 'û',
            0x97 => 'ù',
            0x99 => 'Ö',
            0x9A => 'Ü',
            0xB7 => 'À',
            0xD4 => 'È',
            _ => ' ',
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn hidden_cmd(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;

    const SUB_DISPLAY: &str = "7516b95f-f776-4464-8c53-06167f40cc99";
    const SET_DISPLAY: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";

    const SUB_SLEEP: &str = "238c9fa8-0aad-41ed-83f4-97be242c8f20";
    const SET_SLEEP: &str = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da";

    const SUB_CPU: &str = "54533251-82be-4824-96c1-47b60b740d00";
    const SET_CPU_MIN: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
    const SET_CPU_MAX: &str = "bc5038f7-23e0-4960-96da-33abaf5931ec";
    const SET_CPU_BOOST: &str = "be337238-0d82-4146-a960-4f3749d470c7";

    #[repr(C)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_ext_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(lpSystemPowerStatus: *mut SystemPowerStatus) -> i32;
        fn GlobalMemoryStatusEx(lpBuffer: *mut MemoryStatusEx) -> i32;
    }

    pub fn read_ram() -> (f32, f32, u32) {
        let mut mem = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_ext_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut mem as *mut MemoryStatusEx) } == 0 {
            return (0.0, 0.0, 0);
        }
        let gib = 1024.0 * 1024.0 * 1024.0;
        let total = (mem.ull_total_phys as f64 / gib) as f32;
        let used = ((mem.ull_total_phys.saturating_sub(mem.ull_avail_phys)) as f64 / gib) as f32;
        (used, total, mem.dw_memory_load)
    }

    pub fn read_details(app: &AppHandle) -> SystemDetailsDto {
        let mut s = SystemPowerStatus {
            ac_line_status: 255,
            battery_flag: 255,
            battery_life_percent: 255,
            system_status_flag: 0,
            battery_life_time: u32::MAX,
            battery_full_life_time: u32::MAX,
        };

        let ok = unsafe { GetSystemPowerStatus(&mut s as *mut SystemPowerStatus) } != 0;

        let (battery_present, capacity_percent, on_ac, remaining_minutes, battery_saver_active) =
            if ok {
                let no_batt = (s.battery_flag & 128) != 0;
                let present = !no_batt && s.battery_flag != 255;
                let pct = if present && s.battery_life_percent <= 100 {
                    Some(s.battery_life_percent)
                } else {
                    None
                };
                let ac = match s.ac_line_status {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                };
                let mins = if s.battery_life_time != u32::MAX {
                    Some(s.battery_life_time / 60)
                } else {
                    None
                };
                (present, pct, ac, mins, (s.system_status_flag & 1) != 0)
            } else {
                (false, None, None, None, false)
            };

        let schemes = read_schemes();
        let active = schemes.iter().find(|sc| sc.active);
        let active_scheme = active.map(|sc| sc.name.clone());
        let active_scheme_guid = active.map(|sc| sc.guid.clone());
        let saved = read_backup(app);
        let (ram_used_gb, ram_total_gb, ram_percent) = read_ram();
        let battery_hw = if battery_present {
            read_battery_report_xml()
        } else {
            None
        };

        SystemDetailsDto {
            battery_present,
            capacity_percent,
            on_ac,
            remaining_minutes,
            battery_saver_active,
            battery_hw,
            active_scheme,
            active_scheme_guid,
            schemes,
            current_values: read_current_values(),
            sleep_blockers: read_sleep_blockers(),
            is_elevated: check_elevated(),
            can_restore: saved.is_some(),
            backup_scheme_name: saved.map(|b| b.scheme_name),
            ram_used_gb,
            ram_total_gb,
            ram_percent,
        }
    }

    fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let start = xml.find(&open)? + open.len();
        let end = xml[start..].find(&close)? + start;
        let val = xml[start..end].trim();
        (!val.is_empty()).then(|| val.to_string())
    }

    fn read_battery_report_xml() -> Option<BatteryHardwareDto> {
        let out_path = std::env::temp_dir().join("bo_battery_report.xml");
        let out_str = out_path.to_string_lossy().to_string();
        let ok = hidden_cmd("powercfg")
            .args(["/batteryreport", "/xml", "/output", &out_str])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            return None;
        }
        let xml = fs::read_to_string(&out_path).ok();
        let _ = fs::remove_file(&out_path);
        let xml = xml?;

        let section = xml
            .find("<Batteries>")
            .and_then(|s| xml[s..].find("</Batteries>").map(|e| &xml[s..s + e]))
            .unwrap_or(&xml);

        let model = extract_xml_tag(section, "Name");
        let manufacturer = extract_xml_tag(section, "Manufacturer");
        let design = extract_xml_tag(section, "DesignCapacity").and_then(|v| v.parse::<u32>().ok());
        let full = extract_xml_tag(section, "FullChargeCapacity").and_then(|v| v.parse::<u32>().ok());
        let cycles = extract_xml_tag(section, "CycleCount").and_then(|v| v.parse::<u32>().ok());
        let health = match (design, full) {
            (Some(d), Some(f)) if d > 0 => {
                Some(((f as f64 / d as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
            }
            _ => None,
        };

        Some(BatteryHardwareDto {
            model,
            manufacturer,
            design_capacity_mwh: design,
            full_charge_mwh: full,
            health_percent: health,
            cycle_count: cycles,
        })
    }

    fn extract_guid(line: &str) -> Option<String> {
        for token in line.split_whitespace() {
            let clean = token.trim_matches(|c: char| !c.is_ascii_hexdigit() && c != '-');
            if clean.len() == 36 && clean.chars().filter(|&c| c == '-').count() == 4 {
                return Some(clean.to_lowercase());
            }
        }
        None
    }

    fn read_schemes() -> Vec<PowerSchemeDto> {
        let Ok(out) = hidden_cmd("powercfg").arg("/list").output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let text = decode_cp850(&out.stdout);
        let mut schemes = Vec::new();
        for line in text.lines() {
            if let Some(guid) = extract_guid(line) {
                if let (Some(start), Some(end)) = (line.find('('), line.rfind(')')) {
                    if end > start {
                        let name = line[start + 1..end].trim().to_string();
                        let active = line.trim_end().ends_with('*');
                        schemes.push(PowerSchemeDto { guid, name, active });
                    }
                }
            }
        }
        schemes
    }

    fn read_current_values() -> PowerValuesDto {
        let text = hidden_cmd("powercfg")
            .args(["/qh", "SCHEME_CURRENT"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| decode_cp850(&o.stdout))
            .unwrap_or_default();

        let (disp_ac, disp_dc) = parse_setting_pair(&text, SET_DISPLAY);
        let (sleep_ac, sleep_dc) = parse_setting_pair(&text, SET_SLEEP);
        let (cpu_min_ac, cpu_min_dc) = parse_setting_pair(&text, SET_CPU_MIN);
        let (cpu_max_ac, cpu_max_dc) = parse_setting_pair(&text, SET_CPU_MAX);
        let (boost_ac, boost_dc) = parse_setting_pair(&text, SET_CPU_BOOST);

        PowerValuesDto {
            display_ac_min: disp_ac.map(|s| s / 60),
            display_dc_min: disp_dc.map(|s| s / 60),
            sleep_ac_min: sleep_ac.map(|s| s / 60),
            sleep_dc_min: sleep_dc.map(|s| s / 60),
            cpu_min_ac,
            cpu_max_ac,
            cpu_min_dc,
            cpu_max_dc,
            boost_ac,
            boost_dc,
        }
    }

    fn parse_setting_pair(text: &str, setting_guid: &str) -> (Option<u32>, Option<u32>) {
        let lower_guid = setting_guid.to_lowercase();
        let lines: Vec<&str> = text.lines().collect();
        let Some(pos) = lines
            .iter()
            .position(|l| l.to_ascii_lowercase().contains(&lower_guid))
        else {
            return (None, None);
        };

        let mut hex_values = Vec::new();
        for line in lines.iter().skip(pos + 1) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(idx) = trimmed.rfind("0x") {
                let hex_part = trimmed[idx + 2..].trim().trim_start_matches('0');
                let parsed = if hex_part.is_empty() {
                    Some(0)
                } else {
                    u32::from_str_radix(hex_part, 16).ok()
                };
                if let Some(v) = parsed {
                    hex_values.push(v);
                }
            }
        }

        if hex_values.len() >= 2 {
            let n = hex_values.len();
            (Some(hex_values[n - 2]), Some(hex_values[n - 1]))
        } else {
            (None, None)
        }
    }

    fn read_sleep_blockers() -> Vec<String> {
        let Ok(out) = hidden_cmd("powercfg").arg("/requests").output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let text = decode_cp850(&out.stdout);
        let mut blockers = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && !blockers.contains(&trimmed.to_string()) {
                blockers.push(trimmed.to_string());
            }
        }
        blockers
    }

    fn check_elevated() -> bool {
        hidden_cmd("net")
            .arg("session")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn ensure_backup_on_disk(app: &AppHandle) -> Option<(String, PowerValuesDto)> {
        let _guard = backup_mutex().lock().ok()?;
        let path = backup_path(app)?;
        let schemes = read_schemes();
        let active = schemes.into_iter().find(|s| s.active)?;
        let current_vals = read_current_values();

        if !path.exists() {
            let backup = PowerBackup {
                scheme_guid: active.guid.clone(),
                scheme_name: active.name.clone(),
                values: current_vals.clone(),
                saved_at: now_rfc3339_utc(),
            };
            if let Ok(json) = serde_json::to_string_pretty(&backup) {
                let _ = fs::write(&path, json);
            }
        }
        Some((active.name, current_vals))
    }

    pub fn set_scheme(app: &AppHandle, guid: &str) -> Result<(), String> {
        let t0 = Instant::now();
        if extract_guid(guid).is_none() {
            return Err("GUID de schéma invalide.".into());
        }
        let schemes = read_schemes();
        let before_name = schemes
            .iter()
            .find(|s| s.active)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "inconnu".into());
        let after_name = schemes
            .iter()
            .find(|s| s.guid.eq_ignore_ascii_case(guid))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| guid.to_string());

        let _ = ensure_backup_on_disk(app);

        let out = hidden_cmd("powercfg")
            .args(["/setactive", guid])
            .output()
            .map_err(|e| format!("Erreur powercfg : {e}"))?;

        let ms = t0.elapsed().as_millis() as u64;
        if !out.status.success() {
            let msg = decode_cp850(&out.stderr).trim().to_string();
            write_journal(
                app,
                "power_scheme",
                Some("scheme"),
                Some("active_scheme"),
                Some(before_name),
                Some(after_name),
                "failed",
                ms,
                Some(msg.clone()),
            );
            return Err(msg);
        }

        write_journal(
            app,
            "power_scheme",
            Some("scheme"),
            Some("active_scheme"),
            Some(before_name),
            Some(after_name),
            "applied",
            ms,
            None,
        );
        Ok(())
    }

    pub fn apply_tweaks(
        app: &AppHandle,
        display_ac_min: u32,
        display_dc_min: u32,
        sleep_ac_min: u32,
        sleep_dc_min: u32,
        cpu_max_ac: u32,
        cpu_max_dc: u32,
        boost_ac: u32,
        boost_dc: u32,
    ) -> Result<String, String> {
        let t0 = Instant::now();
        let before_vals = ensure_backup_on_disk(app).map(|(_, v)| v);
        let before_summary = before_vals
            .map(|v| {
                format!(
                    "écran {}/{}m, veille {}/{}m, CPU {}/{}%",
                    v.display_ac_min.unwrap_or(0),
                    v.display_dc_min.unwrap_or(0),
                    v.sleep_ac_min.unwrap_or(0),
                    v.sleep_dc_min.unwrap_or(0),
                    v.cpu_max_ac.unwrap_or(100),
                    v.cpu_max_dc.unwrap_or(100)
                )
            })
            .unwrap_or_else(|| "—".into());

        let disp_ac = display_ac_min.min(240);
        let disp_dc = display_dc_min.min(240);
        let sleep_ac = sleep_ac_min.min(480);
        let sleep_dc = sleep_dc_min.min(480);
        let cpu_ac_v = cpu_max_ac.clamp(30, 100);
        let cpu_dc_v = cpu_max_dc.clamp(30, 100);
        let b_ac_v = boost_ac.min(6);
        let b_dc_v = boost_dc.min(6);

        let after_summary = format!(
            "écran {disp_ac}/{disp_dc}m, veille {sleep_ac}/{sleep_dc}m, CPU {cpu_ac_v}/{cpu_dc_v}%"
        );

        let disp_ac_s = (disp_ac * 60).to_string();
        let disp_dc_s = (disp_dc * 60).to_string();
        let sleep_ac_s = (sleep_ac * 60).to_string();
        let sleep_dc_s = (sleep_dc * 60).to_string();
        let cpu_ac = cpu_ac_v.to_string();
        let cpu_dc = cpu_dc_v.to_string();
        let b_ac = b_ac_v.to_string();
        let b_dc = b_dc_v.to_string();

        let cmds: Vec<(&str, [&str; 5])> = vec![
            ("Écran secteur", ["/setacvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &disp_ac_s]),
            ("Écran batterie", ["/setdcvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &disp_dc_s]),
            ("Veille secteur", ["/setacvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sleep_ac_s]),
            ("Veille batterie", ["/setdcvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sleep_dc_s]),
            ("CPU Max secteur", ["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cpu_ac]),
            ("CPU Max batterie", ["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cpu_dc]),
            ("Turbo Boost secteur", ["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_BOOST, &b_ac]),
            ("Turbo Boost batterie", ["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_BOOST, &b_dc]),
        ];

        let mut applied = 0u32;
        let mut skipped = Vec::new();
        let mut last_err = String::new();

        for (label, args) in cmds {
            let out = hidden_cmd("powercfg")
                .args(args)
                .output()
                .map_err(|e| format!("Erreur powercfg : {e}"))?;
            if out.status.success() {
                applied += 1;
            } else {
                last_err = decode_cp850(&out.stderr).trim().to_string();
                skipped.push(label);
            }
        }

        let ms = t0.elapsed().as_millis() as u64;

        if applied == 0 {
            let msg = if last_err.is_empty() {
                "Aucun réglage n'a pu être appliqué (droits administrateur requis ?)".to_string()
            } else {
                last_err
            };
            write_journal(
                app,
                "power_tweaks",
                Some("tweaks"),
                Some("powercfg"),
                Some(before_summary),
                Some(after_summary),
                "failed",
                ms,
                Some(msg.clone()),
            );
            return Err(msg);
        }

        let _ = hidden_cmd("powercfg")
            .args(["/setactive", "SCHEME_CURRENT"])
            .output();

        write_journal(
            app,
            "power_tweaks",
            Some("tweaks"),
            Some("powercfg"),
            Some(before_summary),
            Some(after_summary),
            "applied",
            ms,
            None,
        );

        if skipped.is_empty() {
            Ok("Paramètres appliqués et journalisés. Sauvegarde persistante enregistrée.".into())
        } else {
            Ok(format!(
                "{applied} réglage(s) appliqué(s) (non supporté(s) sur ce schéma/PC : {}).",
                skipped.join(", ")
            ))
        }
    }

    pub fn restore_backup(app: &AppHandle) -> Result<(), String> {
        let t0 = Instant::now();
        let backup = {
            let _guard = backup_mutex()
                .lock()
                .map_err(|_| "Verrou interne invalide".to_string())?;
            let path = backup_path(app).ok_or_else(|| "Dossier données introuvable".to_string())?;
            let raw = fs::read_to_string(&path)
                .map_err(|_| "Aucune sauvegarde disponible sur disque.".to_string())?;
            serde_json::from_str::<PowerBackup>(&raw)
                .map_err(|_| "Fichier de sauvegarde corrompu.".to_string())?
        };

        let out = hidden_cmd("powercfg")
            .args(["/setactive", &backup.scheme_guid])
            .output()
            .map_err(|e| format!("Erreur restauration schéma : {e}"))?;
        if !out.status.success() {
            let msg = "Impossible de restaurer le schéma d'origine.".to_string();
            write_journal(
                app,
                "power_restore",
                Some("restore"),
                Some("active_scheme"),
                None,
                Some(backup.scheme_name),
                "failed",
                t0.elapsed().as_millis() as u64,
                Some(msg.clone()),
            );
            return Err(msg);
        }

        let v = backup.values;
        if let (Some(da), Some(dd), Some(sa), Some(sd)) = (
            v.display_ac_min,
            v.display_dc_min,
            v.sleep_ac_min,
            v.sleep_dc_min,
        ) {
            let da_s = (da * 60).to_string();
            let dd_s = (dd * 60).to_string();
            let sa_s = (sa * 60).to_string();
            let sd_s = (sd * 60).to_string();

            let cmds = [
                ["/setacvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &da_s],
                ["/setdcvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &dd_s],
                ["/setacvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sa_s],
                ["/setdcvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sd_s],
            ];
            for args in cmds {
                let _ = hidden_cmd("powercfg").args(args).output();
            }
        }
        if let (Some(ca), Some(cd)) = (v.cpu_max_ac, v.cpu_max_dc) {
            let ca_s = ca.to_string();
            let cd_s = cd.to_string();
            let _ = hidden_cmd("powercfg")
                .args(["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &ca_s])
                .output();
            let _ = hidden_cmd("powercfg")
                .args(["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cd_s])
                .output();
        }
        if let (Some(ba), Some(bd)) = (v.boost_ac, v.boost_dc) {
            let ba_s = ba.to_string();
            let bd_s = bd.to_string();
            let _ = hidden_cmd("powercfg")
                .args(["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_BOOST, &ba_s])
                .output();
            let _ = hidden_cmd("powercfg")
                .args(["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_BOOST, &bd_s])
                .output();
        }
        let _ = hidden_cmd("powercfg")
            .args(["/setactive", "SCHEME_CURRENT"])
            .output();

        if let Ok(_guard) = backup_mutex().lock() {
            if let Some(path) = backup_path(app) {
                let _ = fs::remove_file(path);
            }
        }

        write_journal(
            app,
            "power_restore",
            Some("restore"),
            Some("active_scheme"),
            None,
            Some(backup.scheme_name),
            "rolled_back",
            t0.elapsed().as_millis() as u64,
            None,
        );
        Ok(())
    }

    pub fn read_live_activity() -> LiveActivityDto {
        let (ram_used_gb, ram_total_gb, ram_percent) = read_ram();
        let script = r#"
$cores = [Environment]::ProcessorCount
$procs = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
  Where-Object { $_.Name -notin @('_Total', 'Idle') } |
  ForEach-Object {
    [PSCustomObject]@{
      BaseName = ($_.Name -replace '#\d+$', '')
      Cpu = [double]$_.PercentProcessorTime / $cores
      Mem = [double]$_.WorkingSetPrivate / 1MB
    }
  }
$totalCpu = [math]::Round(($procs | Measure-Object Cpu -Sum).Sum, 1)
$top = $procs |
  Group-Object BaseName |
  ForEach-Object {
    [PSCustomObject]@{
      Name = $_.Name
      Count = $_.Count
      Cpu = [math]::Round(($_.Group | Measure-Object Cpu -Sum).Sum, 1)
      Mem = [math]::Round(($_.Group | Measure-Object Mem -Sum).Sum)
    }
  } |
  Sort-Object Cpu, Mem -Descending |
  Select-Object -First 8
[PSCustomObject]@{ TotalCpu = $totalCpu; Top = $top } | ConvertTo-Json -Compress
"#;
        let Ok(out) = hidden_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
        else {
            return LiveActivityDto {
                total_cpu_percent: 0.0,
                ram_used_gb,
                ram_total_gb,
                ram_percent,
                processes: Vec::new(),
            };
        };
        if !out.status.success() {
            return LiveActivityDto {
                total_cpu_percent: 0.0,
                ram_used_gb,
                ram_total_gb,
                ram_percent,
                processes: Vec::new(),
            };
        }
        let raw = decode_cp850(&out.stdout);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim()) else {
            return LiveActivityDto {
                total_cpu_percent: 0.0,
                ram_used_gb,
                ram_total_gb,
                ram_percent,
                processes: Vec::new(),
            };
        };

        let total_cpu = val
            .get("TotalCpu")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .clamp(0.0, 100.0) as f32;

        let items = match val.get("Top") {
            Some(serde_json::Value::Array(arr)) => arr.clone(),
            Some(obj @ serde_json::Value::Object(_)) => vec![obj.clone()],
            _ => Vec::new(),
        };

        let processes = items
            .into_iter()
            .filter_map(|item| {
                let name = item.get("Name")?.as_str()?.to_string();
                let count = item.get("Count")?.as_u64()? as u32;
                let cpu = item.get("Cpu")?.as_f64()? as f32;
                let mem = item.get("Mem")?.as_f64()? as u32;
                Some(ProcessInfoDto {
                    name,
                    count,
                    cpu_percent: cpu,
                    memory_mb: mem,
                })
            })
            .collect();

        LiveActivityDto {
            total_cpu_percent: total_cpu,
            ram_used_gb,
            ram_total_gb,
            ram_percent,
            processes,
        }
    }

    pub fn kill_process(app: &AppHandle, name: &str) -> Result<(), String> {
        let t0 = Instant::now();
        let clean = name.trim();
        let lower = clean.to_ascii_lowercase();
        let protected = [
            "system",
            "idle",
            "csrss",
            "wininit",
            "winlogon",
            "lsass",
            "services",
            "smss",
            "svchost",
            "dwm",
            "explorer",
            "memory compression",
            "registry",
        ];
        if clean.is_empty() || protected.iter().any(|p| lower == *p || lower == format!("{p}.exe"))
        {
            return Err("Processus système protégé : arrêt refusé.".into());
        }

        let image = if lower.ends_with(".exe") {
            clean.to_string()
        } else {
            format!("{clean}.exe")
        };

        let out = hidden_cmd("taskkill")
            .args(["/IM", &image, "/F"])
            .output()
            .map_err(|e| format!("Erreur taskkill : {e}"))?;
        let ms = t0.elapsed().as_millis() as u64;
        if !out.status.success() {
            let err = decode_cp850(&out.stderr).trim().to_string();
            write_journal(
                app,
                "kill_process",
                Some("process"),
                Some(&image),
                None,
                None,
                "failed",
                ms,
                Some(err.clone()),
            );
            return Err(err);
        }

        write_journal(
            app,
            "kill_process",
            Some("process"),
            Some(&image),
            Some("actif".into()),
            Some("arrêté".into()),
            "applied",
            ms,
            None,
        );
        Ok(())
    }

    pub fn relaunch_elevated(app: AppHandle) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy().replace('\'', "''");
        let cmd = format!("Start-Process -FilePath '{}' -Verb RunAs", exe_str);
        let out = hidden_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .output()
            .map_err(|e| format!("Erreur élévation UAC : {e}"))?;
        if !out.status.success() {
            return Err("Élévation administrateur refusée ou annulée.".into());
        }
        app.exit(0);
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
mod unix {
    use super::*;

    extern "C" {
        fn geteuid() -> u32;
    }

    pub fn read_details(_app: &AppHandle) -> SystemDetailsDto {
        let is_elevated = unsafe { geteuid() == 0 };
        SystemDetailsDto {
            battery_present: false,
            capacity_percent: None,
            on_ac: None,
            remaining_minutes: None,
            battery_saver_active: false,
            battery_hw: None,
            active_scheme: None,
            active_scheme_guid: None,
            schemes: Vec::new(),
            current_values: PowerValuesDto {
                display_ac_min: None,
                display_dc_min: None,
                sleep_ac_min: None,
                sleep_dc_min: None,
                cpu_min_ac: None,
                cpu_max_ac: None,
                cpu_min_dc: None,
                cpu_max_dc: None,
                boost_ac: None,
                boost_dc: None,
            },
            sleep_blockers: Vec::new(),
            is_elevated,
            can_restore: false,
            backup_scheme_name: None,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            ram_percent: 0,
        }
    }

    pub fn read_live_activity() -> LiveActivityDto {
        let Ok(out) = Command::new("ps")
            .args(["-eo", "comm,%cpu,rss", "--sort=-%cpu"])
            .output()
        else {
            return LiveActivityDto {
                total_cpu_percent: 0.0,
                ram_used_gb: 0.0,
                ram_total_gb: 0.0,
                ram_percent: 0,
                processes: Vec::new(),
            };
        };
        let processes: Vec<ProcessInfoDto> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1)
            .take(8)
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let name = parts.next()?.to_string();
                let cpu = parts.next()?.replace(',', ".").parse::<f32>().ok()?;
                let rss_kb = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                Some(ProcessInfoDto {
                    name,
                    count: 1,
                    cpu_percent: cpu,
                    memory_mb: rss_kb / 1024,
                })
            })
            .collect();
        LiveActivityDto {
            total_cpu_percent: 0.0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            ram_percent: 0,
            processes,
        }
    }
}

#[tauri::command]
pub fn get_system_details(app: AppHandle) -> SystemDetailsDto {
    #[cfg(target_os = "windows")]
    {
        win::read_details(&app)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::read_details(&app)
    }
}

#[tauri::command]
pub fn get_live_activity() -> LiveActivityDto {
    #[cfg(target_os = "windows")]
    {
        win::read_live_activity()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::read_live_activity()
    }
}

#[tauri::command]
pub fn set_power_scheme(app: AppHandle, guid: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::set_scheme(&app, &guid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, guid);
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn apply_power_tweaks(
    app: AppHandle,
    display_ac_min: u32,
    display_dc_min: u32,
    sleep_ac_min: u32,
    sleep_dc_min: u32,
    cpu_max_ac: u32,
    cpu_max_dc: u32,
    boost_ac: u32,
    boost_dc: u32,
) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        win::apply_tweaks(
            &app,
            display_ac_min,
            display_dc_min,
            sleep_ac_min,
            sleep_dc_min,
            cpu_max_ac,
            cpu_max_dc,
            boost_ac,
            boost_dc,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            app,
            display_ac_min,
            display_dc_min,
            sleep_ac_min,
            sleep_dc_min,
            cpu_max_ac,
            cpu_max_dc,
            boost_ac,
            boost_dc,
        );
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn restore_power_snapshot(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::restore_backup(&app)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn kill_process_by_name(app: AppHandle, name: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::kill_process(&app, &name)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, name);
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn relaunch_as_admin(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::relaunch_elevated(app)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Err("Non pris en charge sur cette plateforme.".into())
    }
}