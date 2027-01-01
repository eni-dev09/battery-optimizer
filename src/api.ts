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

export interface SystemDetailsDto {
  battery_present: boolean;
  capacity_percent: number | null;
  on_ac: boolean | null;
  remaining_minutes: number | null;
  battery_saver_active: boolean;
  active_scheme: string | null;
  sleep_blockers: string[];
  is_elevated: boolean;
}

export interface ProcessInfoDto {
  name: string;
  cpu_percent: number;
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

export function getTopProcesses(): Promise<ProcessInfoDto[]> {
  return invoke<ProcessInfoDto[]>("get_top_processes");
}