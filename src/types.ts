export type AppMode =
  | "dashboard"
  | "intent-picker"
  | "timer-pill"
  | "nudge-card"
  | "blocker-card";

export type SessionState =
  | { kind: "Unassigned" }
  | {
      kind: "Active";
      intent_category: string;
      task_label: string;
      target_minutes: number;
      elapsed_seconds: number;
      is_paused?: boolean;
    }
  | {
      kind: "Distracted";
      grace_remaining_seconds: number;
      offending_app: string;
    }
  | { kind: "AFK" };

export interface LongTermGoal {
  id: number;
  title: string;
  description: string;
  target_category: string;
  deter_categories: string[];
  default_minutes: number;
  is_active: boolean;
  created_at: string;
}

export interface GoogleStatus {
  connected: boolean;
  backend_url: string;
  user_email: string | null;
  is_dev: boolean;
}

export interface UpcomingItem {
  id: string;
  source: "task" | "calendar" | "local";
  title: string;
  when_label: string;
  notes: string;
  suggested_category: string;
  logged_secs?: number;
}

export interface SessionSummary {
  id: number;
  category: string;
  label: string;
  target_secs: number;
  actual_secs: number;
  started_at: string;
  ended_at: string | null;
}

export interface AppUsageSummary {
  exe_name: string;
  display_name?: string | null;
  icon_url?: string | null;
  total_secs: number;
  productive_secs: number;
  leisure_secs: number;
  distracted_secs: number;
  top_category: string;
  is_productive_override: boolean | null;
  classification?: "productive" | "neutral" | "distracting";
}

export interface FragmentationInsight {
  primary_app: string;
  switches: number;
  longest_streak_secs: number;
}

export interface TodayUsageReport {
  date: string;
  device_id: string;
  total_tracked_secs: number;
  productive_secs: number;
  non_productive_secs: number;
  neutral_secs?: number;
  distracting_secs?: number;
  fragmentation?: FragmentationInsight | null;
  apps: AppUsageSummary[];
}

export interface DailyTrendPoint {
  date: string;
  productive_secs: number;
  neutral_secs: number;
  distracting_secs: number;
}

export interface ExtensionStatus {
  connected: boolean;
  last_seen_secs: number | null;
}

export interface IgnoredUpcomingItem {
  item_id: string;
  title: string;
  source: string;
  ignored_at: string;
}

export interface IgnoredScreentimeApp {
  exe_name: string;
  ignored_at: string;
}

export interface DailyTodo {
  id: number;
  title: string;
  category: string;
  is_recurring: boolean;
  is_done_today: boolean;
  task_date: string;
  created_at: string;
}

export interface PhoneAppUsageItem {
  package_name: string;
  app_name: string;
  total_secs: number;
  classification: "productive" | "neutral" | "distracting" | string;
  icon_url?: string | null;
}

export interface PhoneUsageReport {
  date: string;
  device_name: string;
  total_tracked_secs: number;
  productive_secs: number;
  neutral_secs: number;
  distracting_secs: number;
  apps: PhoneAppUsageItem[];
  last_synced_at: string | null;
}

export interface LocalSyncInfo {
  port: number;
  lan_ip: string | null;
}
