export type AppMode = "dashboard" | "intent-picker" | "timer-pill" | "nudge-card";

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
}

export interface UpcomingItem {
  id: string;
  source: "task" | "calendar";
  title: string;
  when_label: string;
  notes: string;
  suggested_category: string;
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
  total_secs: number;
  productive_secs: number;
  leisure_secs: number;
  distracted_secs: number;
  top_category: string;
  is_productive_override: boolean | null;
}

export interface TodayUsageReport {
  date: string;
  device_id: string;
  total_tracked_secs: number;
  productive_secs: number;
  non_productive_secs: number;
  apps: AppUsageSummary[];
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
