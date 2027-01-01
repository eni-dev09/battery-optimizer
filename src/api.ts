import { invoke } from "@tauri-apps/api/core";

export type Risk = "safe" | "moderate";

export interface SettingDto {
  key: string;
  value: string;
  revert: string;
}

export interface ActionDto {
  id: string;
  title: string;
  description: string;
  risk: Risk;
  reversible: boolean;
  settings: SettingDto[];
}

export interface PlanDto {
  actions: ActionDto[];
}

export interface BatteryDto {
  present: boolean;
  capacity_percent: number | null;
  health_percent: number | null;
}

export interface StatusDto {
  platform: string;
  power_source: string;
  battery: BatteryDto;
  plan: PlanDto;
  note: string;
}

export interface EntryDto {
  kind: string;
  action_id: string;
  key: string;
  detail: string;
}

export interface ApplyResultDto {
  success: boolean;
  message: string;
  entries: EntryDto[];
  journal_warning: string | null;
}

export interface RollbackResultDto {
  restored: number;
  journal_warning: string | null;
}

export interface LogEventDto {
  timestamp: string;
  level: string;
  event: string;
  platform: string;
  action_id: string | null;
  key: string | null;
  before: string | null;
  after: string | null;
  result: string;
  duration_ms: number;
  error: string | null;
}

export interface PowerSchemeDto {
  guid: string;
  name: string;
  active: boolean;
}

export interface PowerValuesDto {
  display_ac_min: number | null;
  display_dc_min: number | null;
  sleep_ac_min: number | null;
  sleep_dc_min: number | null;
  cpu_min_ac: number | null;
  cpu_max_ac: number | null;
  cpu_min_dc: number | null;
  cpu_max_dc: number | null;
  boost_ac: number | null;
  boost_dc: number | null;
}

export interface BatteryHardwareDto {
  model: string | null;
  manufacturer: string | null;
  design_capacity_mwh: number | null;
  full_charge_mwh: number | null;
  health_percent: number | null;
  cycle_count: number | null;
}

export interface SystemDetailsDto {
  battery_present: boolean;
  capacity_percent: number | null;
  on_ac: boolean | null;
  remaining_minutes: number | null;
  battery_saver_active: boolean;
  battery_hw: BatteryHardwareDto | null;
  active_scheme: string | null;
  active_scheme_guid: string | null;
  schemes: PowerSchemeDto[];
  current_values: PowerValuesDto;
  sleep_blockers: string[];
  is_elevated: boolean;
  can_restore: boolean;
  backup_scheme_name: string | null;
  ram_used_gb: number;
  ram_total_gb: number;
  ram_percent: number;
}

export interface ProcessInfoDto {
  name: string;
  count: number;
  cpu_percent: number;
  memory_mb: number;
}

export interface LiveActivityDto {
  total_cpu_percent: number;
  ram_used_gb: number;
  ram_total_gb: number;
  ram_percent: number;
  processes: ProcessInfoDto[];
}

export function scan(): Promise<StatusDto> {
  return invoke<StatusDto>("scan");
}

export function apply(): Promise<ApplyResultDto> {
  return invoke<ApplyResultDto>("apply");
}

export function rollback(): Promise<RollbackResultDto> {
  return invoke<RollbackResultDto>("rollback");
}

export function getLogs(limit = 200): Promise<LogEventDto[]> {
  return invoke<LogEventDto[]>("get_logs", { limit });
}

export function getSystemDetails(): Promise<SystemDetailsDto> {
  return invoke<SystemDetailsDto>("get_system_details");
}

export function getLiveActivity(): Promise<LiveActivityDto> {
  return invoke<LiveActivityDto>("get_live_activity");
}

export function setPowerScheme(guid: string): Promise<void> {
  return invoke<void>("set_power_scheme", { guid });
}

export function applyPowerTweaks(params: {
  displayAcMin: number;
  displayDcMin: number;
  sleepAcMin: number;
  sleepDcMin: number;
  cpuMaxAc: number;
  cpuMaxDc: number;
  boostAc: number;
  boostDc: number;
}): Promise<string> {
  return invoke<string>("apply_power_tweaks", {
    displayAcMin: params.displayAcMin,
    displayDcMin: params.displayDcMin,
    sleepAcMin: params.sleepAcMin,
    sleepDcMin: params.sleepDcMin,
    cpuMaxAc: params.cpuMaxAc,
    cpuMaxDc: params.cpuMaxDc,
    boostAc: params.boostAc,
    boostDc: params.boostDc,
  });
}

export function restorePowerSnapshot(): Promise<void> {
  return invoke<void>("restore_power_snapshot");
}

export function killProcessByName(name: string): Promise<void> {
  return invoke<void>("kill_process_by_name", { name });
}

export function relaunchAsAdmin(): Promise<void> {
  return invoke<void>("relaunch_as_admin");
}