use serde::Serialize;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct SystemDetailsDto {
    pub battery_present: bool,
    pub capacity_percent: Option<u8>,
    pub on_ac: Option<bool>,
    pub remaining_minutes: Option<u32>,
    pub battery_saver_active: bool,
    pub active_scheme: Option<String>,
    pub sleep_blockers: Vec<String>,
    pub is_elevated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessInfoDto {
    pub name: String,
    pub cpu_percent: f32,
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

        SystemDetailsDto {
            battery_present,
            capacity_percent,
            on_ac,
            remaining_minutes,
            battery_saver_active,
            active_scheme: read_active_scheme(),
            sleep_blockers: read_sleep_blockers(),
            is_elevated: check_elevated(),
        }
    }

    fn read_active_scheme() -> Option<String> {
        let out = hidden_cmd("powercfg").arg("/getactivescheme").output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let start = text.find('(')?;
        let end = text.rfind(')')?;
        (end > start).then(|| text[start + 1..end].trim().to_string())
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
            if trimmed.starts_with('[') {
                if !blockers.contains(&trimmed.to_string()) {
                    blockers.push(trimmed.to_string());
                }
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

    pub fn read_top_processes() -> Vec<ProcessInfoDto> {
        let script = "Get-Process | Where-Object {$_.CPU -ne $null} | Sort-Object CPU -Descending | Select-Object -First 5 Name, @{Name='Cpu';Expression={[math]::Round($_.CPU, 1)}} | ConvertTo-Json -Compress";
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
                let cpu = item.get("Cpu")?.as_f64()? as f32;
                Some(ProcessInfoDto {
                    name,
                    cpu_percent: cpu,
                })
            })
            .collect()
    }
}

#[cfg(not(target_os = "windows"))]
mod unix {
    use super::*;

    pub fn read_details() -> SystemDetailsDto {
        let is_elevated = unsafe { libc_geteuid() == 0 };
        SystemDetailsDto {
            battery_present: false,
            capacity_percent: None,
            on_ac: None,
            remaining_minutes: None,
            battery_saver_active: false,
            active_scheme: None,
            sleep_blockers: Vec::new(),
            is_elevated,
        }
    }

    extern "C" {
        fn geteuid() -> u32;
    }
    unsafe fn libc_geteuid() -> u32 {
        geteuid()
    }

    pub fn read_top_processes() -> Vec<ProcessInfoDto> {
        let Ok(out) = Command::new("ps")
            .args(["-eo", "comm,%cpu", "--sort=-%cpu"])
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
            .take(5)
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let name = parts.next()?.to_string();
                let cpu = parts.next()?.replace(',', ".").parse::<f32>().ok()?;
                Some(ProcessInfoDto {
                    name,
                    cpu_percent: cpu,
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