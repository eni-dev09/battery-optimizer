use serde::Serialize;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct PowerSchemeDto {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PowerValuesDto {
    pub display_ac_min: Option<u32>,
    pub display_dc_min: Option<u32>,
    pub sleep_ac_min: Option<u32>,
    pub sleep_dc_min: Option<u32>,
    pub cpu_min_ac: Option<u32>,
    pub cpu_max_ac: Option<u32>,
    pub cpu_min_dc: Option<u32>,
    pub cpu_max_dc: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemDetailsDto {
    pub battery_present: bool,
    pub capacity_percent: Option<u8>,
    pub on_ac: Option<bool>,
    pub remaining_minutes: Option<u32>,
    pub battery_saver_active: bool,
    pub active_scheme: Option<String>,
    pub active_scheme_guid: Option<String>,
    pub schemes: Vec<PowerSchemeDto>,
    pub current_values: PowerValuesDto,
    pub sleep_blockers: Vec<String>,
    pub is_elevated: bool,
    pub can_restore: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessInfoDto {
    pub name: String,
    pub count: u32,
    pub cpu_percent: f32,
    pub memory_mb: u32,
}

#[derive(Debug, Clone)]
struct PowerBackup {
    scheme_guid: String,
    values: PowerValuesDto,
}

static BACKUP: OnceLock<Mutex<Option<PowerBackup>>> = OnceLock::new();

fn backup_store() -> &'static Mutex<Option<PowerBackup>> {
    BACKUP.get_or_init(|| Mutex::new(None))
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

    #[repr(C)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(lpSystemPowerStatus: *mut SystemPowerStatus) -> i32;
    }

    pub fn read_details() -> SystemDetailsDto {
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

        let can_restore = backup_store()
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false);

        SystemDetailsDto {
            battery_present,
            capacity_percent,
            on_ac,
            remaining_minutes,
            battery_saver_active,
            active_scheme,
            active_scheme_guid,
            schemes,
            current_values: read_current_values(),
            sleep_blockers: read_sleep_blockers(),
            is_elevated: check_elevated(),
            can_restore,
        }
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
        let text = String::from_utf8_lossy(&out.stdout);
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
            .args(["/q", "SCHEME_CURRENT"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();

        let (disp_ac, disp_dc) = parse_setting_pair(&text, SET_DISPLAY);
        let (sleep_ac, sleep_dc) = parse_setting_pair(&text, SET_SLEEP);
        let (cpu_min_ac, cpu_min_dc) = parse_setting_pair(&text, SET_CPU_MIN);
        let (cpu_max_ac, cpu_max_dc) = parse_setting_pair(&text, SET_CPU_MAX);

        PowerValuesDto {
            display_ac_min: disp_ac.map(|s| s / 60),
            display_dc_min: disp_dc.map(|s| s / 60),
            sleep_ac_min: sleep_ac.map(|s| s / 60),
            sleep_dc_min: sleep_dc.map(|s| s / 60),
            cpu_min_ac,
            cpu_max_ac,
            cpu_min_dc,
            cpu_max_dc,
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
                let hex_part = trimmed[idx + 2..]
                    .trim()
                    .trim_start_matches('0');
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
        let text = String::from_utf8_lossy(&out.stdout);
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

    fn ensure_backup() {
        if let Ok(mut guard) = backup_store().lock() {
            if guard.is_none() {
                let schemes = read_schemes();
                if let Some(active) = schemes.into_iter().find(|s| s.active) {
                    *guard = Some(PowerBackup {
                        scheme_guid: active.guid,
                        values: read_current_values(),
                    });
                }
            }
        }
    }

    pub fn set_scheme(guid: &str) -> Result<(), String> {
        if extract_guid(guid).is_none() {
            return Err("GUID de schéma invalide.".into());
        }
        ensure_backup();
        let out = hidden_cmd("powercfg")
            .args(["/setactive", guid])
            .output()
            .map_err(|e| format!("Erreur powercfg : {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }

    pub fn apply_tweaks(
        display_ac_min: u32,
        display_dc_min: u32,
        sleep_ac_min: u32,
        sleep_dc_min: u32,
        cpu_max_ac: u32,
        cpu_max_dc: u32,
    ) -> Result<(), String> {
        ensure_backup();
        let disp_ac_s = (display_ac_min.min(240) * 60).to_string();
        let disp_dc_s = (display_dc_min.min(240) * 60).to_string();
        let sleep_ac_s = (sleep_ac_min.min(480) * 60).to_string();
        let sleep_dc_s = (sleep_dc_min.min(480) * 60).to_string();
        let cpu_ac = cpu_max_ac.clamp(30, 100).to_string();
        let cpu_dc = cpu_max_dc.clamp(30, 100).to_string();

        let cmds: Vec<[&str; 5]> = vec![
            ["/setacvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &disp_ac_s],
            ["/setdcvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &disp_dc_s],
            ["/setacvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sleep_ac_s],
            ["/setdcvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sleep_dc_s],
            ["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cpu_ac],
            ["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cpu_dc],
        ];

        for args in cmds {
            let out = hidden_cmd("powercfg")
                .args(args)
                .output()
                .map_err(|e| format!("Erreur powercfg : {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(if err.is_empty() {
                    "Échec de modification (droits administrateur requis ?)".into()
                } else {
                    err
                });
            }
        }

        let _ = hidden_cmd("powercfg")
            .args(["/setactive", "SCHEME_CURRENT"])
            .output();
        Ok(())
    }

    pub fn restore_backup() -> Result<(), String> {
        let backup = backup_store()
            .lock()
            .map_err(|_| "Verrou interne invalide".to_string())?
            .take()
            .ok_or_else(|| "Aucune sauvegarde disponible pour cette session.".to_string())?;

        let out = hidden_cmd("powercfg")
            .args(["/setactive", &backup.scheme_guid])
            .output()
            .map_err(|e| format!("Erreur restauration schéma : {e}"))?;
        if !out.status.success() {
            return Err("Impossible de restaurer le schéma d'origine.".into());
        }

        let v = backup.values;
        if let (Some(da), Some(dd), Some(sa), Some(sd), Some(ca), Some(cd)) = (
            v.display_ac_min,
            v.display_dc_min,
            v.sleep_ac_min,
            v.sleep_dc_min,
            v.cpu_max_ac,
            v.cpu_max_dc,
        ) {
            let da_s = (da * 60).to_string();
            let dd_s = (dd * 60).to_string();
            let sa_s = (sa * 60).to_string();
            let sd_s = (sd * 60).to_string();
            let ca_s = ca.to_string();
            let cd_s = cd.to_string();

            let cmds = [
                ["/setacvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &da_s],
                ["/setdcvalueindex", "SCHEME_CURRENT", SUB_DISPLAY, SET_DISPLAY, &dd_s],
                ["/setacvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sa_s],
                ["/setdcvalueindex", "SCHEME_CURRENT", SUB_SLEEP, SET_SLEEP, &sd_s],
                ["/setacvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &ca_s],
                ["/setdcvalueindex", "SCHEME_CURRENT", SUB_CPU, SET_CPU_MAX, &cd_s],
            ];
            for args in cmds {
                let _ = hidden_cmd("powercfg").args(args).output();
            }
            let _ = hidden_cmd("powercfg")
                .args(["/setactive", "SCHEME_CURRENT"])
                .output();
        }
        Ok(())
    }

    pub fn read_top_processes() -> Vec<ProcessInfoDto> {
        let script = r#"
$cores = [Environment]::ProcessorCount
Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
  Where-Object { $_.Name -notin @('_Total', 'Idle') } |
  ForEach-Object {
    [PSCustomObject]@{
      BaseName = ($_.Name -replace '#\d+$', '')
      Cpu = [double]$_.PercentProcessorTime / $cores
      Mem = [double]$_.WorkingSetPrivate / 1MB
    }
  } |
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
  Select-Object -First 8 |
  ConvertTo-Json -Compress
"#;
        let Ok(out) = hidden_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim()) else {
            return Vec::new();
        };
        let items = match val {
            serde_json::Value::Array(arr) => arr,
            obj @ serde_json::Value::Object(_) => vec![obj],
            _ => return Vec::new(),
        };
        items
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
            .collect()
    }

    pub fn relaunch_elevated(app: tauri::AppHandle) -> Result<(), String> {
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

    pub fn read_details() -> SystemDetailsDto {
        let is_elevated = unsafe { geteuid() == 0 };
        SystemDetailsDto {
            battery_present: false,
            capacity_percent: None,
            on_ac: None,
            remaining_minutes: None,
            battery_saver_active: false,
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
            },
            sleep_blockers: Vec::new(),
            is_elevated,
            can_restore: false,
        }
    }

    pub fn read_top_processes() -> Vec<ProcessInfoDto> {
        let Ok(out) = Command::new("ps")
            .args(["-eo", "comm,%cpu,rss", "--sort=-%cpu"])
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&out.stdout)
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
            .collect()
    }
}

#[tauri::command]
pub fn get_system_details() -> SystemDetailsDto {
    #[cfg(target_os = "windows")]
    {
        win::read_details()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::read_details()
    }
}

#[tauri::command]
pub fn get_top_processes() -> Vec<ProcessInfoDto> {
    #[cfg(target_os = "windows")]
    {
        win::read_top_processes()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::read_top_processes()
    }
}

#[tauri::command]
pub fn set_power_scheme(guid: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::set_scheme(&guid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = guid;
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn apply_power_tweaks(
    display_ac_min: u32,
    display_dc_min: u32,
    sleep_ac_min: u32,
    sleep_dc_min: u32,
    cpu_max_ac: u32,
    cpu_max_dc: u32,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::apply_tweaks(
            display_ac_min,
            display_dc_min,
            sleep_ac_min,
            sleep_dc_min,
            cpu_max_ac,
            cpu_max_dc,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (display_ac_min, display_dc_min, sleep_ac_min, sleep_dc_min, cpu_max_ac, cpu_max_dc);
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn restore_power_snapshot() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::restore_backup()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Non pris en charge sur cette plateforme.".into())
    }
}

#[tauri::command]
pub fn relaunch_as_admin(app: tauri::AppHandle) -> Result<(), String> {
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