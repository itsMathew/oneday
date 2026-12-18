import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import logoUrl from "../../Logo SVG.svg";
import type {
  DailyTodo,
  DailyTrendPoint,
  GoogleStatus,
  IgnoredScreentimeApp,
  IgnoredUpcomingItem,
  LocalSyncInfo,
  LongTermGoal,
  PhoneUsageReport,
  SessionState,
  SessionSummary,
  TodayUsageReport,
  UpcomingItem,
} from "../types";
import {
  ArrowRightIcon,
  CalendarIcon,
  CheckIcon,
  CheckSquareIcon,
  ClockIcon,
  ClockOffIcon,
  FocusIcon,
  GlobeIcon,
  GripVerticalIcon,
  MinimizeIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  RefreshIcon,
  SettingsIcon,
  ShieldAlertIcon,
  TargetIcon,
  TrashIcon,
  XIcon,
} from "./Icons";

interface Props {
  sessionState?: SessionState | null;
  actionError?: string | null;
  onClearActionError?: () => void;
  googleStatus: GoogleStatus;
  upcomingItems: UpcomingItem[];
  loadingGoogle: boolean;
  googleError: string | null;
  goals: LongTermGoal[];
  recentSessions: SessionSummary[];
  todayUsage: TodayUsageReport | null;
  phoneUsage?: PhoneUsageReport | null;
  localSyncInfo?: LocalSyncInfo | null;
  ignoredUpcoming: IgnoredUpcomingItem[];
  ignoredScreentime: IgnoredScreentimeApp[];
  distractingItems: string[];
  neutralItems?: string[];
  autostart: boolean;
  closeToTray: boolean;
  hideIslandGaming?: boolean;
  soundReminders?: boolean;
  telemetryEnabled?: boolean;
  extensionConnected?: boolean;
  forcedTab?: "overview" | "sessions" | "goals" | "settings";
  onReplayOnboarding?: () => void;
  onToggleAutostart: (enabled: boolean) => void;
  onToggleCloseToTray: (enabled: boolean) => void;
  onToggleHideIslandGaming?: (enabled: boolean) => void;
  onToggleSoundReminders?: (enabled: boolean) => void;
  onToggleTelemetry?: (enabled: boolean) => void;
  onSaveGoogleConfig: (backendUrl: string) => Promise<void>;
  onConnectGoogle: () => Promise<void>;
  onDisconnectGoogle: () => Promise<void>;
  onRefreshUpcoming: () => Promise<void>;
  onAddGoal: (
    title: string,
    description: string,
    targetCategory: string,
    deterCategories: string[],
    defaultMinutes: number
  ) => Promise<void>;
  onToggleGoal: (id: number, isActive: boolean) => Promise<void>;
  onDeleteGoal: (id: number) => Promise<void>;
  onToggleAppProductive: (exeName: string, isProductive: boolean | null) => Promise<void>;
  onIgnoreUpcoming: (item: UpcomingItem) => Promise<void>;
  onRestoreUpcoming: (itemId: string) => Promise<void>;
  onIgnoreScreentime: (exeName: string) => Promise<void>;
  onRestoreScreentime: (exeName: string) => Promise<void>;
  onAddDistractingItem: (name: string) => Promise<void>;
  onRemoveDistractingItem: (name: string) => Promise<void>;
  onAddNeutralItem?: (name: string) => Promise<void>;
  onRemoveNeutralItem?: (name: string) => Promise<void>;
  onRenameSession?: (sessionId: number, label: string) => Promise<void>;
  onReorderUpcoming: (reordered: UpcomingItem[]) => Promise<void>;
  onAddLocalTask: (title: string, category: string) => Promise<void>;
  dailyTodos: DailyTodo[];
  onAddDailyTodo: (title: string, category: string, isRecurring: boolean) => Promise<void>;
  onToggleDailyTodo: (id: number) => Promise<void>;
  onDeleteDailyTodo: (id: number) => Promise<void>;
  onClearPhoneUsage?: () => Promise<void>;
  onOpenPicker: (prefill?: { category: string; label: string }) => void;
  onQuickStart: (category: string, label: string, minutes: number) => void;
  onTogglePause?: () => void;
  onEndSession?: () => void;
  onReturnToPill?: () => void;
  /** Last duration the person chose, so one-click starts feel predictable. */
  preferredMinutes?: number;
}

function formatTimerClock(seconds: number): string {
  const m = Math.floor(seconds / 60).toString().padStart(2, "0");
  const s = (seconds % 60).toString().padStart(2, "0");
  return `${m}:${s}`;
}

function formatDuration(secs: number): string {
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  const rem = m % 60;
  return rem > 0 ? `${h}h ${rem}m` : `${h}h`;
}

function normalizeAppGroupKey(name: string, rawId: string): string {
  const cleanName = name
    .trim()
    .toLowerCase()
    .replace(/\.exe$/i, "")
    .replace(/\s+/g, " ");
  const cleanRaw = rawId
    .trim()
    .toLowerCase()
    .replace(/^www\./, "")
    .replace(/\.exe$/i, "");

  // Known cross-platform aliases (domain / package / desktop exe)
  const hay = `${cleanName} ${cleanRaw}`;
  if (hay.includes("instagram")) return "instagram";
  if (hay.includes("youtube")) return "youtube";
  if (hay.includes("reddit")) return "reddit";
  if (hay.includes("tiktok") || hay.includes("musically")) return "tiktok";
  if (hay.includes("netflix")) return "netflix";
  if (hay.includes("twitch")) return "twitch";
  if (hay.includes("spotify")) return "spotify";
  if (hay.includes("discord")) return "discord";
  if (hay.includes("slack")) return "slack";
  if (hay.includes("notion")) return "notion";
  if (hay.includes("obsidian")) return "obsidian";
  if (hay.includes("whatsapp")) return "whatsapp";
  if (hay.includes("telegram")) return "telegram";
  if (cleanRaw === "x.com" || cleanRaw === "twitter.com" || cleanRaw === "com.twitter.android" || cleanName === "x" || cleanName === "twitter") {
    return "x";
  }

  return cleanName || cleanRaw.replace(/\.(com|org|net|io|tv|app)$/i, "");
}

function toLocalDateStr(d: Date = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function formatDateLabel(dateStr: string): string {
  const today = toLocalDateStr(new Date());
  const yestDate = new Date();
  yestDate.setDate(yestDate.getDate() - 1);
  const yest = toLocalDateStr(yestDate);
  if (dateStr === today) return "Today";
  if (dateStr === yest) return "Yesterday";
  const [y, m, d] = dateStr.split("-").map(Number);
  if (!y || !m || !d) return dateStr;
  return new Date(y, m - 1, d).toLocaleDateString([], {
    month: "short",
    day: "numeric",
  });
}

export function Dashboard({
  sessionState = null,
  actionError = null,
  onClearActionError,
  googleStatus,
  upcomingItems,
  loadingGoogle,
  googleError,
  goals,
  recentSessions,
  todayUsage,
  phoneUsage = null,
  localSyncInfo = null,
  ignoredUpcoming,
  ignoredScreentime,
  distractingItems,
  neutralItems = [],
  autostart,
  closeToTray,
  hideIslandGaming = false,
  soundReminders = true,
  telemetryEnabled = false,
  extensionConnected = false,
  forcedTab,
  onReplayOnboarding,
  onToggleAutostart,
  onToggleCloseToTray,
  onToggleHideIslandGaming,
  onToggleSoundReminders,
  onToggleTelemetry,
  onSaveGoogleConfig,
  onConnectGoogle,
  onDisconnectGoogle,
  onRefreshUpcoming,
  onAddGoal,
  onToggleGoal,
  onDeleteGoal,
  onToggleAppProductive,
  onIgnoreUpcoming,
  onRestoreUpcoming,
  onIgnoreScreentime,
  onRestoreScreentime,
  onAddDistractingItem,
  onRemoveDistractingItem,
  onAddNeutralItem,
  onRemoveNeutralItem,
  onRenameSession,
  onReorderUpcoming,
  onAddLocalTask,
  dailyTodos,
  onAddDailyTodo,
  onToggleDailyTodo,
  onDeleteDailyTodo,
  onClearPhoneUsage,
  onOpenPicker,
  onQuickStart,
  onTogglePause,
  onEndSession,
  onReturnToPill,
  preferredMinutes = 25,
}: Props) {
  const [activeTabState, setActiveTabState] = useState<
    "overview" | "sessions" | "goals" | "settings"
  >("overview");
  const activeTab = forcedTab ?? activeTabState;
  const setActiveTab = setActiveTabState;
  const [draggedIdx, setDraggedIdx] = useState<number | null>(null);
  const [dragOverIdx, setDragOverIdx] = useState<number | null>(null);
  const dragStateRef = useRef<{ from: number | null; over: number | null }>({
    from: null,
    over: null,
  });
  const upcomingRef = useRef(upcomingItems);
  upcomingRef.current = upcomingItems;

  const [localTaskTitle, setLocalTaskTitle] = useState("");
  const [localTaskCat, setLocalTaskCat] = useState("Building");
  const [todoTitle, setTodoTitle] = useState("");
  const [todoCat, setTodoCat] = useState("Building");
  const [todoRecurring, setTodoRecurring] = useState(true);
  const [newDistractName, setNewDistractName] = useState("");
  const [newNeutralName, setNewNeutralName] = useState("");
  const [showOtherApps, setShowOtherApps] = useState(false);
  const [usageDeviceFilter, setUsageDeviceFilter] = useState<"desktop" | "phone" | "all">("desktop");
  const [confirmForgetPhone, setConfirmForgetPhone] = useState(false);
  const [quickCat, setQuickCat] = useState<"Building" | "Learning" | "Gaming" | "Chilling">("Building");
  const [quickMins, setQuickMins] = useState<number>(preferredMinutes);
  const [editingSessionId, setEditingSessionId] = useState<number | null>(null);
  const [editingSessionLabel, setEditingSessionLabel] = useState("");
  const [selectedHistoryDate, setSelectedHistoryDate] = useState<string>(toLocalDateStr());
  const [historyUsage, setHistoryUsage] = useState<TodayUsageReport | null>(null);
  const [weeklyTrend, setWeeklyTrend] = useState<DailyTrendPoint[]>([]);
  const [loadingHistoryUsage, setLoadingHistoryUsage] = useState(false);
  const [showAllHistorySessions, setShowAllHistorySessions] = useState(false);
  const [showHistoryOtherApps, setShowHistoryOtherApps] = useState(false);

  useEffect(() => {
    if (activeTab !== "sessions") return;
    invoke<DailyTrendPoint[]>("get_weekly_trend")
      .then(setWeeklyTrend)
      .catch(() => {});
  }, [activeTab, recentSessions]);

  useEffect(() => {
    if (activeTab !== "sessions") return;
    setLoadingHistoryUsage(true);
    invoke<TodayUsageReport>("get_usage_for_date", { date: selectedHistoryDate })
      .then((rep) => {
        setHistoryUsage(rep);
        setShowHistoryOtherApps(false);
      })
      .catch(() => setHistoryUsage(null))
      .finally(() => setLoadingHistoryUsage(false));
  }, [activeTab, selectedHistoryDate]);

  useEffect(() => {
    const handlePointerMove = (e: PointerEvent) => {
      if (dragStateRef.current.from === null) return;
      const el = document.elementFromPoint(e.clientX, e.clientY);
      const row = el?.closest("[data-task-idx]") as HTMLElement | null;
      if (row) {
        const idx = Number(row.dataset.taskIdx);
        if (!Number.isNaN(idx) && dragStateRef.current.over !== idx) {
          dragStateRef.current.over = idx;
          setDragOverIdx(idx);
        }
      }
    };

    const handlePointerUp = () => {
      const { from, over } = dragStateRef.current;
      if (from !== null && over !== null && from !== over) {
        const next = [...upcomingRef.current];
        const [moved] = next.splice(from, 1);
        if (moved) {
          next.splice(over, 0, moved);
          onReorderUpcoming(next);
        }
      }
      dragStateRef.current = { from: null, over: null };
      setDraggedIdx(null);
      setDragOverIdx(null);
    };

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    window.addEventListener("pointercancel", handlePointerUp);
    return () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
      window.removeEventListener("pointercancel", handlePointerUp);
    };
  }, [onReorderUpcoming]);

  const startTaskDrag = (idx: number, e: React.PointerEvent) => {
    // Do not start drag if clicking a button inside the row
    if ((e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    dragStateRef.current = { from: idx, over: idx };
    setDraggedIdx(idx);
    setDragOverIdx(idx);
  };

  const handleCreateLocalTask = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!localTaskTitle.trim()) return;
    await onAddLocalTask(localTaskTitle.trim(), localTaskCat);
    setLocalTaskTitle("");
  };

  const handleCreateDailyTodo = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!todoTitle.trim()) return;
    await onAddDailyTodo(todoTitle.trim(), todoCat, todoRecurring);
    setTodoTitle("");
  };
  const [showBackendConfig, setShowBackendConfig] = useState(false);
  const [backendUrl, setBackendUrl] = useState(googleStatus.backend_url || "");
  const [savingConfig, setSavingConfig] = useState(false);

  const [showAddGoal, setShowAddGoal] = useState(false);
  const [goalTitle, setGoalTitle] = useState("");
  const [goalDesc, setGoalDesc] = useState("");
  const [goalTargetCat, setGoalTargetCat] = useState("Building");
  const [goalMinutes, setGoalMinutes] = useState(25);
  const [deterCats, setDeterCats] = useState<string[]>(["Gaming"]);

  const toggleDeterCat = (cat: string) => {
    setDeterCats((prev) =>
      prev.includes(cat) ? prev.filter((c) => c !== cat) : [...prev, cat]
    );
  };

  const handleSaveBackendUrl = async () => {
    setSavingConfig(true);
    try {
      await onSaveGoogleConfig(backendUrl.trim());
      setShowBackendConfig(false);
    } finally {
      setSavingConfig(false);
    }
  };

  const handleCreateGoal = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!goalTitle.trim()) return;
    await onAddGoal(
      goalTitle.trim(),
      goalDesc.trim(),
      goalTargetCat,
      deterCats.length > 0 ? deterCats : ["Gaming"],
      goalMinutes
    );
    setGoalTitle("");
    setGoalDesc("");
    setShowAddGoal(false);
  };

  const win = getCurrentWindow();

  const todayKey = toLocalDateStr();
  const focusTodaySecs = recentSessions.reduce((sum, s) => {
    const d = new Date(s.started_at);
    return !Number.isNaN(d.getTime()) && toLocalDateStr(d) === todayKey
      ? sum + (s.actual_secs || 0)
      : sum;
  }, 0);
  const activeGoal = goals.find((g) => g.is_active);
  const intentionTitle = upcomingItems[0]?.title || activeGoal?.title || "";
  const distractionSecs = todayUsage?.distracting_secs ?? 0;

  const activeSession = sessionState?.kind === "Active" ? sessionState : null;

  return (
    <div className="dashboard">
      {/* ── Top Titlebar ── */}
      <header className="dash-header" data-tauri-drag-region>
        <div className="dash-brand" data-tauri-drag-region>
          <div className="picker-badge dash-brand-badge">
            <img src={logoUrl} alt="OneDay" className="dash-brand-logo" />
          </div>
          <div data-tauri-drag-region>
            <h1 className="dash-title" data-tauri-drag-region>
              OneDay
            </h1>
          </div>
        </div>

        <nav className="dash-nav" role="tablist" aria-label="Dashboard sections">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "overview"}
            className={`dash-nav-btn${activeTab === "overview" ? " active" : ""}`}
            onClick={() => setActiveTab("overview")}
          >
            Overview
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "sessions"}
            data-tour="sessions-tab"
            className={`dash-nav-btn${activeTab === "sessions" ? " active" : ""}`}
            onClick={() => setActiveTab("sessions")}
          >
            History
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "goals"}
            className={`dash-nav-btn${activeTab === "goals" ? " active" : ""}`}
            onClick={() => setActiveTab("goals")}
          >
            Goals
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "settings"}
            className={`dash-nav-btn${activeTab === "settings" ? " active" : ""}`}
            onClick={() => setActiveTab("settings")}
          >
            Settings
          </button>
        </nav>

        <div className="dash-header-actions">
          {activeSession && onReturnToPill ? (
            <button
              type="button"
              className="dash-primary-btn"
              data-tour="start-focus-btn"
              title="Collapse back to floating timer pill"
              onClick={onReturnToPill}
            >
              <span
                className={`cat-dot cat-${activeSession.intent_category.toLowerCase()}`}
              />
              <span>
                {activeSession.intent_category} ·{" "}
                {formatTimerClock(activeSession.elapsed_seconds)}
              </span>
              <ArrowRightIcon size={14} />
            </button>
          ) : (
            <button
              type="button"
              className="dash-primary-btn"
              data-tour="start-focus-btn"
              onClick={() => onOpenPicker()}
            >
              <span>Start Focus</span>
              <ArrowRightIcon size={14} />
            </button>
          )}

          <div className="win-controls">
            <button
              type="button"
              className="win-btn"
              title="Minimize"
              aria-label="Minimize window"
              onClick={() => win.minimize().catch(() => {})}
            >
              <MinimizeIcon size={13} />
            </button>
            <button
              type="button"
              className="win-btn close"
              title="Close"
              aria-label="Close window"
              onClick={() => win.close().catch(() => {})}
            >
              <XIcon size={13} />
            </button>
          </div>
        </div>
      </header>

      {actionError && (
        <div className="dash-error dash-global-error" role="alert">
          <span>{actionError}</span>
          {onClearActionError && (
            <button
              type="button"
              className="dash-error-retry"
              onClick={onClearActionError}
            >
              Dismiss
            </button>
          )}
        </div>
      )}

      {/* ── Page Content ── */}
      {activeTab === "overview" ? (
        <div className="dash-grid">
          {/* ── Today strip: live session controls if active, otherwise intention + stats ── */}
          <div className={`dash-intention-strip${activeSession ? " live" : ""}`}>
            {activeSession ? (
              <>
                <div className="intention-main">
                  <span className="intention-label">
                    Current {activeSession.intent_category} session
                    {activeSession.is_paused ? " · Paused" : ""}
                  </span>
                  <span className="intention-title">
                    {activeSession.task_label || activeSession.intent_category}
                  </span>
                </div>
                <div className="intention-stats">
                  <span className="intention-stat">
                    <ClockIcon size={13} />
                    {formatTimerClock(activeSession.elapsed_seconds)}
                    {activeSession.target_minutes > 0
                      ? ` / ${activeSession.target_minutes}m`
                      : ""}
                  </span>
                  <span
                    className="intention-stat"
                    title="Focus sessions completed today"
                  >
                    <FocusIcon size={13} />
                    {formatDuration(focusTodaySecs)} focused
                  </span>
                </div>
                <div className="intention-live-actions">
                  {onTogglePause && (
                    <button
                      type="button"
                      className="dash-secondary-btn small"
                      onClick={onTogglePause}
                    >
                      {activeSession.is_paused ? (
                        <PlayIcon size={11} />
                      ) : (
                        <PauseIcon size={11} />
                      )}
                      <span>{activeSession.is_paused ? "Resume" : "Pause"}</span>
                    </button>
                  )}
                  {onEndSession && (
                    <button
                      type="button"
                      className="dash-secondary-btn small"
                      onClick={onEndSession}
                    >
                      <span>End</span>
                    </button>
                  )}
                  {onReturnToPill && (
                    <button
                      type="button"
                      className="intention-start"
                      onClick={onReturnToPill}
                    >
                      <span>Floating pill</span>
                      <ArrowRightIcon size={11} />
                    </button>
                  )}
                </div>
              </>
            ) : (
              <>
                <div className="intention-main">
                  <span className="intention-label">Today's intention</span>
                  <span className="intention-title">
                    {intentionTitle || "Nothing picked yet"}
                  </span>
                </div>
                <div className="intention-stats">
                  <span
                    className="intention-stat"
                    title="Focus sessions completed today"
                  >
                    <FocusIcon size={13} />
                    {formatDuration(focusTodaySecs)} focused
                  </span>
                  {distractionSecs > 0 && (
                    <span
                      className={`intention-stat${distractionSecs >= 900 ? " warn" : ""}`}
                      title="Time on apps and sites you marked distracting"
                    >
                      <ShieldAlertIcon size={13} />
                      {formatDuration(distractionSecs)} off-track
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  className="intention-start"
                  onClick={() => onOpenPicker()}
                >
                  <PlayIcon size={11} />
                  <span>{intentionTitle ? "Start" : "Pick a focus"}</span>
                </button>
              </>
            )}
          </div>

          {/* ── Right Column: Tasks ── */}
          <section className="dash-col dash-col-tasks">
            <div className="dash-card dash-card-grow" data-tour="tasks-card">
            <div className="card-header">
              <div className="card-title-group">
                <CalendarIcon size={15} />
                <h2>Tasks</h2>
              </div>
              <div className="card-actions">
                {googleStatus.is_dev && (
                  <button
                    type="button"
                    className="icon-btn"
                    title="Dev: Switch Backend URL"
                    onClick={() => {
                      setBackendUrl(googleStatus.backend_url);
                      setShowBackendConfig((v) => !v);
                    }}
                  >
                    <SettingsIcon size={13} />
                  </button>
                )}
                {googleStatus.connected ? (
                  <>
                    <button
                      type="button"
                      className="icon-btn"
                      title="Refresh tasks & events"
                      disabled={loadingGoogle}
                      onClick={() => onRefreshUpcoming()}
                    >
                      <RefreshIcon size={13} className={loadingGoogle ? "spin" : ""} />
                    </button>
                    <button
                      type="button"
                      className="text-btn"
                      onClick={() => onDisconnectGoogle()}
                    >
                      Disconnect
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="dash-secondary-btn small"
                    disabled={loadingGoogle}
                    onClick={() => onConnectGoogle()}
                  >
                    {loadingGoogle ? "Connecting..." : "Connect Google"}
                  </button>
                )}
              </div>
            </div>

            {googleStatus.user_email && googleStatus.connected && (
              <div className="google-account-bar">
                <span className="status-dot connected" />
                <CheckSquareIcon size={12} />
                <span>Synced with {googleStatus.user_email}</span>
              </div>
            )}

            {googleError && (
              <div className="dash-error">
                <span>{googleError}</span>
                <button
                  type="button"
                  className="dash-error-retry"
                  onClick={() => onRefreshUpcoming()}
                >
                  Retry
                </button>
              </div>
            )}

            {googleStatus.is_dev && showBackendConfig && (
              <div className="google-setup-box" style={{ marginBottom: 10 }}>
                <div className="oauth-form">
                  <p className="setup-hint">
                    <strong>Dev Only:</strong> Override backend URL (leave empty to use hosted default):
                  </p>
                  <input
                    className="dash-input"
                    placeholder="http://127.0.0.1:8787"
                    value={backendUrl}
                    onChange={(e) => setBackendUrl(e.target.value)}
                  />
                  <div className="oauth-btn-row">
                    <button
                      type="button"
                      className="dash-primary-btn"
                      disabled={savingConfig}
                      onClick={handleSaveBackendUrl}
                    >
                      {savingConfig ? "Saving..." : "Save Dev URL"}
                    </button>
                    <button
                      type="button"
                      className="dash-secondary-btn"
                      onClick={() => {
                        setBackendUrl("");
                        onSaveGoogleConfig("").then(() => setShowBackendConfig(false));
                      }}
                    >
                      Reset to Hosted
                    </button>
                    <button
                      type="button"
                      className="dash-secondary-btn"
                      onClick={() => setShowBackendConfig(false)}
                    >
                      Cancel
                    </button>
                  </div>
                </div>
              </div>
            )}

            {/* ── Compact Quick Start Bar ── */}
            <div className="quick-start-bar">
              <div className="quick-cats">
                {(["Building", "Learning", "Gaming", "Chilling"] as const).map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    className={`quick-cat-pill cat-${cat.toLowerCase()}${
                      quickCat === cat ? " active" : ""
                    }`}
                    onClick={() => setQuickCat(cat)}
                  >
                    {cat}
                  </button>
                ))}
              </div>
              <div className="quick-dur-row">
                <div className="quick-durs">
                  {[
                    ...(preferredMinutes > 0 && ![25, 45].includes(preferredMinutes)
                      ? [{ label: `${preferredMinutes}m`, mins: preferredMinutes }]
                      : []),
                    { label: "25m", mins: 25 },
                    { label: "45m", mins: 45 },
                    { label: "Open", mins: 0 },
                  ].map((d) => (
                    <button
                      key={d.label}
                      type="button"
                      className={`quick-dur-btn${quickMins === d.mins ? " active" : ""}`}
                      onClick={() => setQuickMins(d.mins)}
                    >
                      {d.label}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  className="quick-go-btn"
                  onClick={() => onQuickStart(quickCat, "", quickMins)}
                >
                  <PlayIcon size={11} />
                  <span>Go</span>
                </button>
              </div>
            </div>

            {/* ── Quick Add Task ── */}
              <form className="local-task-form" onSubmit={handleCreateLocalTask}>
                <input
                  className="dash-input"
                  placeholder="Add a task..."
                  value={localTaskTitle}
                  onChange={(e) => setLocalTaskTitle(e.target.value)}
                  maxLength={80}
                />
                <select
                  className="dash-select local-task-cat"
                  value={localTaskCat}
                  onChange={(e) => setLocalTaskCat(e.target.value)}
                >
                  <option value="Building">Building</option>
                  <option value="Learning">Learning</option>
                </select>
                <button
                  type="submit"
                  className="dash-primary-btn"
                  disabled={!localTaskTitle.trim()}
                >
                  <PlusIcon size={13} />
                </button>
              </form>

              <div className="upcoming-list">
                {loadingGoogle && upcomingItems.length === 0 ? (
                  <div className="empty-state">Syncing...</div>
                ) : upcomingItems.length === 0 ? (
                  <div className="empty-state">No tasks yet.</div>
                ) : (
                  upcomingItems.map((item, idx) => (
                    <div
                      key={item.id}
                      data-task-idx={idx}
                      onPointerDown={(e) => startTaskDrag(idx, e)}
                      className={`upcoming-item${
                        draggedIdx === idx ? " dragging" : ""
                      }${dragOverIdx === idx && draggedIdx !== idx ? " drag-over" : ""}`}
                    >
                      <span className="upcoming-grip" title="Drag to reorder">
                        <GripVerticalIcon size={12} />
                      </span>
                      <div className="upcoming-icon">
                        {item.source === "calendar" ? (
                          <CalendarIcon size={14} />
                        ) : (
                          <CheckSquareIcon size={14} />
                        )}
                      </div>
                      <div className="upcoming-body">
                        <div className="upcoming-title">{item.title}</div>
                        <div className="upcoming-meta">
                          <span
                            className={`task-logged-meta${
                              (item.logged_secs ?? 0) > 0 ? " has-time" : ""
                            }`}
                          >
                            {(item.logged_secs ?? 0) > 0
                              ? `${formatDuration(item.logged_secs!)} logged`
                              : "New"}
                          </span>
                          {item.source === "calendar" && item.when_label && (
                            <span>· {item.when_label}</span>
                          )}
                        </div>
                      </div>
                      <div className="upcoming-actions">
                        <button
                          type="button"
                          className="pick-item-btn"
                          title={`Start a ${
                            preferredMinutes > 0 ? `${preferredMinutes}m` : "Open"
                          } focus session on this task`}
                          onClick={() =>
                            onQuickStart(
                              item.suggested_category,
                              item.title,
                              preferredMinutes
                            )
                          }
                        >
                          <span>Start</span>
                          <ArrowRightIcon size={12} />
                        </button>
                        <button
                          type="button"
                          className="upcoming-ignore-btn"
                          title={
                            item.source === "local"
                              ? "Remove local task"
                              : "Ignore this item"
                          }
                          onClick={() => onIgnoreUpcoming(item)}
                        >
                          <XIcon size={12} />
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>

              {/* ── Daily Todo Checklist ── */}
              <div className="daily-todo-section">
                <div className="daily-todo-header">
                  <div className="card-title-group">
                    <CheckSquareIcon size={14} />
                    <h3>Daily Todo</h3>
                  </div>
                  {dailyTodos.length > 0 && (
                    <span className="daily-todo-count">
                      {dailyTodos.filter((t) => t.is_done_today).length}/{dailyTodos.length} done
                    </span>
                  )}
                </div>

                <form className="local-task-form daily-todo-form" onSubmit={handleCreateDailyTodo}>
                  <input
                    className="dash-input"
                    placeholder="Add a daily or today-only todo..."
                    value={todoTitle}
                    onChange={(e) => setTodoTitle(e.target.value)}
                    maxLength={80}
                  />
                  <select
                    className="dash-select local-task-cat"
                    value={todoCat}
                    onChange={(e) => setTodoCat(e.target.value)}
                  >
                    <option value="Building">Building</option>
                    <option value="Learning">Learning</option>
                  </select>
                  <button
                    type="button"
                    className={`daily-repeat-toggle${todoRecurring ? " active" : ""}`}
                    onClick={() => setTodoRecurring((v) => !v)}
                    title={
                      todoRecurring
                        ? "Repeats every day (click to make today-only)"
                        : "Today only (click to repeat every day)"
                    }
                  >
                    <RefreshIcon size={11} />
                    <span>{todoRecurring ? "Daily" : "Today"}</span>
                  </button>
                  <button
                    type="submit"
                    className="dash-primary-btn"
                    disabled={!todoTitle.trim()}
                    title="Add todo"
                  >
                    <PlusIcon size={13} />
                  </button>
                </form>

                <div className="daily-todo-list">
                  {dailyTodos.length === 0 ? (
                    <div className="empty-state">
                      No daily todos yet. Add recurring habits or tasks for today.
                    </div>
                  ) : (
                    dailyTodos.map((todo) => (
                      <div
                        key={todo.id}
                        className={`daily-todo-item${todo.is_done_today ? " done" : ""}`}
                      >
                        <button
                          type="button"
                          className={`daily-todo-check${todo.is_done_today ? " checked" : ""}`}
                          onClick={() => onToggleDailyTodo(todo.id)}
                          title={todo.is_done_today ? "Mark incomplete" : "Mark done for today"}
                        >
                          {todo.is_done_today && <CheckIcon size={11} />}
                        </button>
                        <div className="daily-todo-body">
                          <span className="daily-todo-title">{todo.title}</span>
                          <span
                            className={`daily-todo-badge${
                              todo.is_recurring ? " recurring" : " today-only"
                            }`}
                          >
                            {todo.is_recurring ? "Daily" : "Today"}
                          </span>
                        </div>
                        <div className="upcoming-actions">
                          {!todo.is_done_today && (
                            <button
                              type="button"
                              className="pick-item-btn"
                              title={`Start a ${
                                preferredMinutes > 0 ? `${preferredMinutes}m` : "Open"
                              } focus session on this todo`}
                              onClick={() =>
                                onQuickStart(todo.category, todo.title, preferredMinutes)
                              }
                            >
                              <span>Start</span>
                              <ArrowRightIcon size={12} />
                            </button>
                          )}
                          <button
                            type="button"
                            className="upcoming-ignore-btn"
                            title={
                              todo.is_recurring
                                ? "Delete recurring daily todo"
                                : "Delete todo"
                            }
                            onClick={() => onDeleteDailyTodo(todo.id)}
                          >
                            <XIcon size={12} />
                          </button>
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>
          </div>
        </section>

        {/* ── Left Column: Screen Time (dominant) ── */}
        <section className="dash-col dash-col-usage">
          <div className="dash-card dash-card-grow" data-tour="usage-card">
            <div className="card-header compact">
              <div className="card-title-group">
                <ClockIcon size={15} />
                <h2>Screen Time</h2>
              </div>
              <div className="usage-header-right">
                <div className="device-filter-toggle" role="group" aria-label="Device filter">
                  {(["desktop", "phone", "all"] as const).map((mode) => (
                    <button
                      key={mode}
                      type="button"
                      className={`device-filter-btn${
                        usageDeviceFilter === mode ? " active" : ""
                      }`}
                      onClick={() => setUsageDeviceFilter(mode)}
                    >
                      {mode === "desktop" ? "Desktop" : mode === "phone" ? "Phone" : "All"}
                    </button>
                  ))}
                </div>
                <span
                  className={`ext-status-pill${extensionConnected ? " live" : ""}`}
                  title={
                    extensionConnected
                      ? "Browser extension is actively reporting website tabs"
                      : "Tracking desktop apps only (load the browser extension for website breakdown)"
                  }
                >
                  <span className="ext-status-dot" />
                  <span>{extensionConnected ? "Extension live" : "Apps only"}</span>
                </span>
                {usageDeviceFilter === "desktop" && todayUsage && todayUsage.total_tracked_secs > 0 && (
                  <span className="muted-count">
                    {formatDuration(todayUsage.total_tracked_secs)} today
                  </span>
                )}
                {usageDeviceFilter === "phone" && phoneUsage && phoneUsage.total_tracked_secs > 0 && (
                  <span className="muted-count">
                    {formatDuration(phoneUsage.total_tracked_secs)} today
                  </span>
                )}
                {usageDeviceFilter === "all" && (
                  <span className="muted-count">
                    {formatDuration(
                      (todayUsage?.total_tracked_secs ?? 0) +
                        (phoneUsage?.total_tracked_secs ?? 0)
                    )}{" "}
                    today
                  </span>
                )}
              </div>
            </div>

            {usageDeviceFilter === "phone" ? (
              !phoneUsage || phoneUsage.apps.length === 0 ? (
                <div className="phone-sync-empty">
                  <div className="empty-state" style={{ paddingBottom: 6 }}>
                    No phone screen time synced today yet.
                  </div>
                  <div className="phone-sync-hint">
                    <span>Sync locally from the Android app (no cloud servers):</span>
                    {localSyncInfo?.lan_ip && (
                      <code>http://{localSyncInfo.lan_ip}:{localSyncInfo.port}</code>
                    )}
                    <code>http://127.0.0.1:{localSyncInfo?.port ?? 47322} (via ADB)</code>
                  </div>
                </div>
              ) : (
                <>
                  <div className="usage-insight-box">
                    <div className="usage-summary-row">
                      <span className="usage-pill-stat">
                        Most time: <strong>{phoneUsage.apps[0].app_name}</strong> (
                        {formatDuration(phoneUsage.apps[0].total_secs)})
                      </span>
                      <span className="usage-pill-stat productive">
                        Productive: {formatDuration(phoneUsage.productive_secs)}
                      </span>
                      {phoneUsage.distracting_secs > 0 && (
                        <span className="usage-pill-stat">
                          Distracting: {formatDuration(phoneUsage.distracting_secs)}
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="usage-bars">
                    {(() => {
                      const maxSecs = phoneUsage.apps[0].total_secs || 1;
                      return phoneUsage.apps.map((app) => {
                        const pct = Math.max(4, Math.round((app.total_secs / maxSecs) * 100));
                        const fillClass =
                          app.classification === "productive"
                            ? "prod"
                            : app.classification === "distracting"
                              ? "distracting"
                              : "neutral";
                        return (
                          <div key={app.package_name} className="usage-bar-row">
                            <div className="usage-bar-meta">
                              {app.icon_url && (
                                <img
                                  src={app.icon_url}
                                  alt=""
                                  className="usage-app-icon"
                                  onError={(e) => {
                                    e.currentTarget.style.display = "none";
                                  }}
                                />
                              )}
                              <span className="usage-exe" title={app.package_name}>
                                {app.app_name}
                              </span>
                              <span className="device-source-tag phone">Phone</span>
                              <span className="usage-time">
                                {formatDuration(app.total_secs)}
                              </span>
                            </div>
                            <div className="usage-track">
                              <div
                                className={`usage-fill ${fillClass}`}
                                style={{ width: `${pct}%` }}
                              />
                            </div>
                          </div>
                        );
                      });
                    })()}
                  </div>
                </>
              )
            ) : usageDeviceFilter === "all" ? (
              (() => {
                const combinedProd =
                  (todayUsage?.productive_secs ?? 0) +
                  (phoneUsage?.productive_secs ?? 0);
                const combinedDist =
                  (todayUsage?.distracting_secs ?? 0) +
                  (phoneUsage?.distracting_secs ?? 0);
                const groupMap = new Map<
                  string,
                  {
                    key: string;
                    name: string;
                    secs: number;
                    desktopSecs: number;
                    phoneSecs: number;
                    cls: string;
                    iconUrl: string | null;
                  }
                >();

                const addToGroup = (
                  rawId: string,
                  name: string,
                  secs: number,
                  cls: string,
                  iconUrl: string | null,
                  device: "desktop" | "phone"
                ) => {
                  const groupKey = normalizeAppGroupKey(name, rawId);
                  const existing = groupMap.get(groupKey);
                  if (!existing) {
                    groupMap.set(groupKey, {
                      key: groupKey,
                      name,
                      secs,
                      desktopSecs: device === "desktop" ? secs : 0,
                      phoneSecs: device === "phone" ? secs : 0,
                      cls,
                      iconUrl,
                    });
                  } else {
                    existing.secs += secs;
                    if (device === "desktop") existing.desktopSecs += secs;
                    else existing.phoneSecs += secs;
                    if (!existing.iconUrl && iconUrl) existing.iconUrl = iconUrl;
                    if (cls === "distracting" || (cls === "productive" && existing.cls === "neutral")) {
                      existing.cls = cls;
                    }
                    // Prefer clean capitalized name over raw domain/exe
                    if (existing.name.includes(".") && !name.includes(".")) {
                      existing.name = name;
                    }
                  }
                };

                for (const a of todayUsage?.apps ?? []) {
                  addToGroup(
                    a.exe_name,
                    a.display_name || a.exe_name,
                    a.total_secs,
                    a.classification ?? "neutral",
                    a.icon_url ?? null,
                    "desktop"
                  );
                }
                for (const a of phoneUsage?.apps ?? []) {
                  addToGroup(
                    a.package_name,
                    a.app_name,
                    a.total_secs,
                    a.classification,
                    a.icon_url ?? null,
                    "phone"
                  );
                }

                const mergedApps = Array.from(groupMap.values()).sort(
                  (a, b) => b.secs - a.secs
                );

                if (mergedApps.length === 0) {
                  return (
                    <div className="empty-state">
                      No desktop or phone screen time tracked today yet.
                    </div>
                  );
                }

                const maxSecs = mergedApps[0].secs || 1;
                return (
                  <>
                    <div className="usage-insight-box">
                      <div className="usage-summary-row">
                        <span className="usage-pill-stat">
                          Most time: <strong>{mergedApps[0].name}</strong> (
                          {formatDuration(mergedApps[0].secs)})
                        </span>
                        <span className="usage-pill-stat productive">
                          Productive: {formatDuration(combinedProd)}
                        </span>
                        {combinedDist > 0 && (
                          <span className="usage-pill-stat">
                            Distracting: {formatDuration(combinedDist)}
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="usage-bars">
                      {mergedApps.map((item) => {
                        const pct = Math.max(4, Math.round((item.secs / maxSecs) * 100));
                        const fillClass =
                          item.cls === "productive"
                            ? "prod"
                            : item.cls === "distracting"
                              ? "distracting"
                              : "neutral";
                        return (
                          <div key={item.key} className="usage-bar-row">
                            <div className="usage-bar-meta">
                              {item.iconUrl && (
                                <img
                                  src={item.iconUrl}
                                  alt=""
                                  className="usage-app-icon"
                                  onError={(e) => {
                                    e.currentTarget.style.display = "none";
                                  }}
                                />
                              )}
                              <span className="usage-exe">{item.name}</span>
                              {item.desktopSecs > 0 && (
                                <span className="device-source-tag desktop">
                                  Desktop{item.phoneSecs > 0 ? ` ${formatDuration(item.desktopSecs)}` : ""}
                                </span>
                              )}
                              {item.phoneSecs > 0 && (
                                <span className="device-source-tag phone">
                                  Phone{item.desktopSecs > 0 ? ` ${formatDuration(item.phoneSecs)}` : ""}
                                </span>
                              )}
                              <span className="usage-time">
                                {formatDuration(item.secs)}
                              </span>
                            </div>
                            <div className="usage-track">
                              <div
                                className={`usage-fill ${fillClass}`}
                                style={{ width: `${pct}%` }}
                              />
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </>
                );
              })()
            ) : !todayUsage || todayUsage.apps.length === 0 ? (
              <div className="empty-state">
                Tracking your active apps &amp; websites.
              </div>
            ) : (
              <>
                {(() => {
                  const topApp = todayUsage.apps[0];
                  const activeGoal = goals.find((g) => g.is_active);
                  const distractingSecs = todayUsage.distracting_secs ?? 0;
                  const topDistraction = todayUsage.apps.find(
                    (a) =>
                      a.classification === "distracting" ||
                      distractingItems.includes(a.exe_name.toLowerCase())
                  );
                  const frag = todayUsage.fragmentation;
                  const pendingTask = upcomingItems[0];
                  const targetLabel = pendingTask?.title || activeGoal?.title;

                  return (
                    <div className="usage-insight-box">
                      <div className="usage-summary-row">
                        <span className="usage-pill-stat">
                          Most time: <strong>{topApp.display_name || topApp.exe_name}</strong> ({formatDuration(topApp.total_secs)})
                        </span>
                        <span className="usage-pill-stat productive">
                          Productive: {formatDuration(todayUsage.productive_secs)}
                        </span>
                      </div>

                      {distractingSecs >= 900 ? (
                        <div className="what-could-do">
                          <ShieldAlertIcon size={14} className="what-icon" />
                          <div className="what-text">
                            {topDistraction && topDistraction.total_secs >= 900 ? (
                              <>
                                <strong>{formatDuration(topDistraction.total_secs)}</strong> on{" "}
                                {topDistraction.display_name || topDistraction.exe_name}
                                {distractingSecs > topDistraction.total_secs + 60
                                  ? ` (${formatDuration(distractingSecs)} distracting total)`
                                  : ""}{" "}
                                today.
                              </>
                            ) : (
                              <>
                                <strong>{formatDuration(distractingSecs)}</strong> across
                                distracting apps &amp; sites today.
                              </>
                            )}
                            {targetLabel
                              ? ` Ready to jump back into "${targetLabel}"?`
                              : " Ready to lock back in?"}
                          </div>
                          {(pendingTask || activeGoal) && (
                            <button
                              type="button"
                              className="what-cta"
                              onClick={() =>
                                pendingTask
                                  ? onQuickStart(
                                      pendingTask.suggested_category,
                                      pendingTask.title,
                                      preferredMinutes
                                    )
                                  : activeGoal &&
                                    onQuickStart(
                                      activeGoal.target_category,
                                      activeGoal.title,
                                      activeGoal.default_minutes
                                    )
                              }
                            >
                              Focus now
                            </button>
                          )}
                        </div>
                      ) : frag ? (
                        <div className="what-could-do">
                          <ClockIcon size={14} className="what-icon" />
                          <div className="what-text">
                            You switched out of <strong>{frag.primary_app}</strong>{" "}
                            {frag.switches} times in 20m — longest uninterrupted streak:{" "}
                            <strong>{formatDuration(frag.longest_streak_secs)}</strong>.
                          </div>
                        </div>
                      ) : null}
                    </div>
                  );
                })()}

                <div className="usage-bars">
                  {(() => {
                    const maxSecs = todayUsage.apps[0].total_secs || 1;
                    const mainApps = todayUsage.apps.filter((a) => a.total_secs >= 30);
                    const minorApps = todayUsage.apps.filter((a) => a.total_secs < 30);
                    const visibleApps = mainApps.length > 0 ? mainApps : todayUsage.apps;
                    const minorList = mainApps.length > 0 ? minorApps : [];
                    const minorTotalSecs = minorList.reduce((acc, a) => acc + a.total_secs, 0);

                    const renderUsageRow = (app: (typeof todayUsage.apps)[number]) => {
                      const pct = Math.max(4, Math.round((app.total_secs / maxSecs) * 100));
                      const tier =
                        app.classification ??
                        (app.productive_secs >= app.leisure_secs + app.distracted_secs
                          ? "productive"
                          : "neutral");
                      const fillClass =
                        tier === "productive"
                          ? "prod"
                          : tier === "distracting"
                            ? "distracting"
                            : "neutral";
                      const isWebsite = !app.exe_name.toLowerCase().endsWith(".exe");
                      const isExplicitProd = app.is_productive_override === true;
                      const isDistracting =
                        tier === "distracting" ||
                        distractingItems.includes(app.exe_name.toLowerCase());
                      const label = app.display_name || app.exe_name;
                      return (
                        <div key={app.exe_name} className="usage-bar-row">
                          <div className="usage-bar-meta">
                            {app.icon_url ? (
                              <img
                                src={app.icon_url}
                                alt=""
                                className="usage-app-icon"
                                onError={(e) => {
                                  e.currentTarget.style.display = "none";
                                }}
                              />
                            ) : isWebsite ? (
                              <GlobeIcon size={16} className="usage-web-icon" />
                            ) : null}
                            <span className="usage-exe" title={app.exe_name}>
                              {label}
                            </span>
                            <div className="usage-row-actions">
                              <button
                                type="button"
                                className={`usage-icon-btn prod-toggle${isExplicitProd ? " active" : ""}`}
                                title={
                                  isExplicitProd
                                    ? "Marked productive (click to reset)"
                                    : "Mark as productive"
                                }
                                onClick={() =>
                                  onToggleAppProductive(
                                    app.exe_name,
                                    isExplicitProd ? null : true
                                  )
                                }
                              >
                                <CheckIcon size={13} />
                              </button>
                              <button
                                type="button"
                                className={`usage-icon-btn distract-toggle${isDistracting ? " active" : ""}`}
                                title={
                                  isDistracting
                                    ? "Prompting on open (click to remove)"
                                    : "Prompt to close when opened"
                                }
                                onClick={() =>
                                  isDistracting
                                    ? onRemoveDistractingItem(app.exe_name)
                                    : onAddDistractingItem(app.exe_name)
                                }
                              >
                                <ShieldAlertIcon size={13} />
                              </button>
                              <button
                                type="button"
                                className="usage-icon-btn ignore-toggle"
                                title="Ignore from screentime"
                                onClick={() => onIgnoreScreentime(app.exe_name)}
                              >
                                <ClockOffIcon size={13} />
                              </button>
                            </div>
                            <span className="usage-time">{formatDuration(app.total_secs)}</span>
                          </div>
                          <div className="usage-track">
                            <div
                              className={`usage-fill ${fillClass}`}
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                        </div>
                      );
                    };

                    return (
                      <>
                        {visibleApps.map(renderUsageRow)}
                        {minorList.length > 0 && (
                          <>
                            <button
                              type="button"
                              className="other-apps-toggle"
                              onClick={() => setShowOtherApps((v) => !v)}
                            >
                              <span>
                                {showOtherApps ? "Hide" : "Other"} ({minorList.length} under 30s)
                              </span>
                              <span>{formatDuration(minorTotalSecs)} total</span>
                            </button>
                            {showOtherApps && minorList.map(renderUsageRow)}
                          </>
                        )}
                      </>
                    );
                  })()}
                </div>
              </>
            )}
          </div>
        </section>
      </div>
      ) : activeTab === "sessions" ? (
        /* ── History Page (Past Screen Time + Focus Sessions) ── */
        <div className="history-page" data-tour="sessions-page">
          {weeklyTrend.length > 0 && (
            <div className="weekly-trend-strip">
              {(() => {
                const maxDaySecs = Math.max(
                  1,
                  ...weeklyTrend.map(
                    (pt) => pt.productive_secs + pt.neutral_secs + pt.distracting_secs
                  )
                );
                return weeklyTrend.map((pt) => {
                  const total = pt.productive_secs + pt.neutral_secs + pt.distracting_secs;
                  const stackH = total > 0 ? Math.max(4, Math.round((total / maxDaySecs) * 28)) : 0;
                  const prodH = total > 0 ? Math.round((pt.productive_secs / total) * stackH) : 0;
                  const distH = total > 0 ? Math.round((pt.distracting_secs / total) * stackH) : 0;
                  const neutH = Math.max(0, stackH - prodH - distH);
                  const [y, m, d] = pt.date.split("-").map(Number);
                  const shortDay =
                    pt.date === toLocalDateStr()
                      ? "Today"
                      : y && m && d
                        ? new Date(y, m - 1, d).toLocaleDateString([], { weekday: "short" })
                        : pt.date;
                  return (
                    <button
                      key={pt.date}
                      type="button"
                      className={`trend-day-btn${selectedHistoryDate === pt.date ? " active" : ""}`}
                      onClick={() => setSelectedHistoryDate(pt.date)}
                      title={`${formatDateLabel(pt.date)}: ${formatDuration(pt.productive_secs)} productive, ${formatDuration(pt.distracting_secs)} distracting`}
                    >
                      <div className="trend-bar-track">
                        {stackH > 0 && (
                          <div className="trend-bar-stack" style={{ height: stackH }}>
                            {prodH > 0 && <div className="trend-seg prod" style={{ height: prodH }} />}
                            {neutH > 0 && <div className="trend-seg neutral" style={{ height: neutH }} />}
                            {distH > 0 && <div className="trend-seg dist" style={{ height: distH }} />}
                          </div>
                        )}
                      </div>
                      <span className="trend-day-label">{shortDay}</span>
                      <span className="trend-day-total">
                        {total > 0 ? formatDuration(total) : "—"}
                      </span>
                    </button>
                  );
                });
              })()}
            </div>
          )}

          <div className="dash-grid history-grid">
            {/* Left: Past Screen Time */}
            <section className="dash-col dash-col-usage">
              <div className="dash-card dash-card-grow">
                <div className="card-header compact">
                  <div className="card-title-group">
                    <GlobeIcon size={16} />
                    <h2>Screen Time — {formatDateLabel(selectedHistoryDate)}</h2>
                  </div>
                  {historyUsage && (
                    <span className="muted-count">
                      {formatDuration(historyUsage.total_tracked_secs)} total
                    </span>
                  )}
                </div>

                {loadingHistoryUsage ? (
                  <div className="empty-state">Loading screen time...</div>
                ) : !historyUsage || historyUsage.apps.length === 0 ? (
                  <div className="empty-state">
                    No screen time recorded for {formatDateLabel(selectedHistoryDate)}.
                  </div>
                ) : (
                  <>
                    <div className="usage-insight-box">
                      <div className="usage-summary-row">
                        <span className="usage-pill-stat productive">
                          Productive: {formatDuration(historyUsage.productive_secs)}
                        </span>
                        <span className="usage-pill-stat">
                          Neutral: {formatDuration(historyUsage.neutral_secs ?? 0)}
                        </span>
                        <span className="usage-pill-stat">
                          Distracting: {formatDuration(historyUsage.distracting_secs ?? 0)}
                        </span>
                      </div>
                    </div>

                    <div className="usage-bars">
                      {(() => {
                        const maxSecs = historyUsage.apps[0].total_secs || 1;
                        const mainApps = historyUsage.apps.filter((a) => a.total_secs >= 30);
                        const minorApps = historyUsage.apps.filter((a) => a.total_secs < 30);
                        const visibleApps = mainApps.length > 0 ? mainApps : historyUsage.apps;
                        const minorList = mainApps.length > 0 ? minorApps : [];
                        const minorTotalSecs = minorList.reduce((acc, a) => acc + a.total_secs, 0);

                        const renderRow = (app: (typeof historyUsage.apps)[number]) => {
                          const pct = Math.max(4, Math.round((app.total_secs / maxSecs) * 100));
                          const tier =
                            app.classification ??
                            (app.productive_secs >= app.leisure_secs + app.distracted_secs
                              ? "productive"
                              : "neutral");
                          const fillClass =
                            tier === "productive"
                              ? "prod"
                              : tier === "distracting"
                                ? "distracting"
                                : "neutral";
                          const isWebsite = !app.exe_name.toLowerCase().endsWith(".exe");
                          const label = app.display_name || app.exe_name;
                          return (
                            <div key={app.exe_name} className="usage-bar-row">
                              <div className="usage-bar-meta">
                                {app.icon_url ? (
                                  <img
                                    src={app.icon_url}
                                    alt=""
                                    className="usage-app-icon"
                                    onError={(e) => {
                                      e.currentTarget.style.display = "none";
                                    }}
                                  />
                                ) : isWebsite ? (
                                  <GlobeIcon size={16} className="usage-web-icon" />
                                ) : null}
                                <span className="usage-exe" title={app.exe_name}>
                                  {label}
                                </span>
                                <span className="usage-time">{formatDuration(app.total_secs)}</span>
                              </div>
                              <div className="usage-track">
                                <div
                                  className={`usage-fill ${fillClass}`}
                                  style={{ width: `${pct}%` }}
                                />
                              </div>
                            </div>
                          );
                        };

                        return (
                          <>
                            {visibleApps.map(renderRow)}
                            {minorList.length > 0 && (
                              <>
                                <button
                                  type="button"
                                  className="other-apps-toggle"
                                  onClick={() => setShowHistoryOtherApps((v) => !v)}
                                >
                                  <span>
                                    {showHistoryOtherApps ? "Hide" : "Other"} ({minorList.length} under 30s)
                                  </span>
                                  <span>{formatDuration(minorTotalSecs)} total</span>
                                </button>
                                {showHistoryOtherApps && minorList.map(renderRow)}
                              </>
                            )}
                          </>
                        );
                      })()}
                    </div>
                  </>
                )}
              </div>
            </section>

            {/* Right: Past Sessions */}
            <section className="dash-col dash-col-tasks">
              <div className="dash-card dash-card-grow">
                <div className="card-header compact">
                  <div className="card-title-group">
                    <ClockIcon size={16} />
                    <h2>Sessions</h2>
                  </div>
                  <div className="history-mode-toggle">
                    <button
                      type="button"
                      className={`history-mode-btn${!showAllHistorySessions ? " active" : ""}`}
                      onClick={() => setShowAllHistorySessions(false)}
                    >
                      {formatDateLabel(selectedHistoryDate)}
                    </button>
                    <button
                      type="button"
                      className={`history-mode-btn${showAllHistorySessions ? " active" : ""}`}
                      onClick={() => setShowAllHistorySessions(true)}
                    >
                      All
                    </button>
                  </div>
                </div>

                {(() => {
                  const filtered = showAllHistorySessions
                    ? recentSessions
                    : recentSessions.filter((s) => {
                        const d = new Date(s.started_at);
                        return !Number.isNaN(d.getTime()) && toLocalDateStr(d) === selectedHistoryDate;
                      });

                  if (filtered.length === 0) {
                    return (
                      <div className="empty-state">
                        {showAllHistorySessions
                          ? "No focus sessions logged yet."
                          : `No sessions logged on ${formatDateLabel(selectedHistoryDate)}.`}
                      </div>
                    );
                  }

                  const groups: Array<{
                    dateKey: string;
                    label: string;
                    totalSecs: number;
                    items: SessionSummary[];
                  }> = [];

                  for (const s of filtered) {
                    const d = new Date(s.started_at);
                    const dateKey = Number.isNaN(d.getTime()) ? "Unknown" : toLocalDateStr(d);
                    let g = groups.find((x) => x.dateKey === dateKey);
                    if (!g) {
                      g = {
                        dateKey,
                        label: formatDateLabel(dateKey),
                        totalSecs: 0,
                        items: [],
                      };
                      groups.push(g);
                    }
                    g.totalSecs += s.actual_secs;
                    g.items.push(s);
                  }

                  const fmtTime = (iso: string | null) => {
                    if (!iso) return "";
                    const d = new Date(iso);
                    if (Number.isNaN(d.getTime())) return "";
                    return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
                  };

                  return (
                    <div className="upcoming-list">
                      {groups.map((group) => (
                        <div key={group.dateKey} className="session-day-group">
                          <div className="session-day-divider">
                            <span>{group.label}</span>
                            <span>{formatDuration(group.totalSecs)}</span>
                          </div>
                          {group.items.map((s) => {
                            const startT = fmtTime(s.started_at);
                            const endT = fmtTime(s.ended_at);
                            const timeRange = startT && endT ? `${startT}–${endT}` : startT;
                            const qualityPct =
                              s.target_secs > 0
                                ? Math.min(100, Math.round((s.actual_secs / s.target_secs) * 100))
                                : null;
                            const isEditing = editingSessionId === s.id;
                            return (
                              <div key={s.id} className="recent-row session-history-row">
                                <span className={`cat-dot cat-${s.category.toLowerCase()}`} />
                                <span className={`recent-cat cat-${s.category.toLowerCase()}`}>
                                  {s.category}
                                </span>

                                <div className="session-main">
                                  {isEditing ? (
                                    <input
                                      className="session-rename-input"
                                      autoFocus
                                      value={editingSessionLabel}
                                      onChange={(e) => setEditingSessionLabel(e.target.value)}
                                      onBlur={() => {
                                        if (onRenameSession && editingSessionLabel.trim() !== s.label) {
                                          onRenameSession(s.id, editingSessionLabel.trim());
                                        }
                                        setEditingSessionId(null);
                                      }}
                                      onKeyDown={(e) => {
                                        if (e.key === "Enter") {
                                          if (onRenameSession) {
                                            onRenameSession(s.id, editingSessionLabel.trim());
                                          }
                                          setEditingSessionId(null);
                                        } else if (e.key === "Escape") {
                                          setEditingSessionId(null);
                                        }
                                      }}
                                    />
                                  ) : (
                                    <button
                                      type="button"
                                      className="recent-label-btn"
                                      title="Click to rename session"
                                      onClick={() => {
                                        setEditingSessionId(s.id);
                                        setEditingSessionLabel(s.label || "");
                                      }}
                                    >
                                      {s.label || "Untitled session"}
                                    </button>
                                  )}
                                  {timeRange && <span className="session-time-range">{timeRange}</span>}
                                </div>

                                <div className="recent-right session-meta">
                                  {qualityPct !== null && (
                                    <span
                                      className="focus-quality-pill"
                                      title={`Completed ${formatDuration(s.actual_secs)} of ${Math.round(s.target_secs / 60)}m target`}
                                    >
                                      {qualityPct}% of {Math.round(s.target_secs / 60)}m
                                    </span>
                                  )}
                                  <span className="recent-dur session-actual-dur">{formatDuration(s.actual_secs)}</span>
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      ))}
                    </div>
                  );
                })()}
              </div>
            </section>
          </div>
        </div>
      ) : activeTab === "goals" ? (
        /* ── Dedicated Long-Term Goals Page ── */
        <div className="goals-page" data-tour="goals-page">
          <div className="dash-card dash-card-grow">
            <div className="card-header">
              <div className="card-title-group">
                <TargetIcon size={16} />
                <h2>Long-Term Goals</h2>
              </div>
              <button
                type="button"
                className="dash-secondary-btn small"
                onClick={() => setShowAddGoal((v) => !v)}
              >
                <PlusIcon size={12} />
                <span>{showAddGoal ? "Close" : "Add Goal"}</span>
              </button>
            </div>

            <p className="section-desc">
              Active goals nudge and deter you when you try to pick distracting categories like Gaming.
            </p>

            <div className="goals-scroll-area">
              {showAddGoal && (
                <form className="goal-form" onSubmit={handleCreateGoal}>
                  <input
                    className="dash-input"
                    placeholder="Goal title (e.g. LeetCode Practice)"
                    value={goalTitle}
                    onChange={(e) => setGoalTitle(e.target.value)}
                    maxLength={60}
                    required
                  />
                  <input
                    className="dash-input"
                    placeholder="Note / why it matters (optional)"
                    value={goalDesc}
                    onChange={(e) => setGoalDesc(e.target.value)}
                    maxLength={100}
                  />
                  <div className="goal-form-row">
                    <div className="goal-field">
                      <label>Target</label>
                      <select
                        className="dash-select"
                        value={goalTargetCat}
                        onChange={(e) => setGoalTargetCat(e.target.value)}
                      >
                        <option value="Building">Building</option>
                        <option value="Learning">Learning</option>
                      </select>
                    </div>
                    <div className="goal-field">
                      <label>Duration</label>
                      <select
                        className="dash-select"
                        value={goalMinutes}
                        onChange={(e) => setGoalMinutes(Number(e.target.value))}
                      >
                        <option value={25}>25m</option>
                        <option value={45}>45m</option>
                        <option value={90}>90m</option>
                      </select>
                    </div>
                  </div>

                  <div className="deter-picker">
                    <span className="deter-label">Deter when choosing:</span>
                    <div className="deter-chips">
                      {["Gaming", "Chilling"].map((cat) => (
                        <button
                          key={cat}
                          type="button"
                          className={`deter-chip${deterCats.includes(cat) ? " active" : ""}`}
                          onClick={() => toggleDeterCat(cat)}
                        >
                          {cat}
                        </button>
                      ))}
                    </div>
                  </div>

                  <button type="submit" className="dash-primary-btn full">
                    Save Long-Term Goal
                  </button>
                </form>
              )}

              <div className="goals-list">
                {goals.length === 0 ? (
                  <div className="empty-state">
                    Add a goal like <strong>LeetCode Practice</strong> to deter Gaming and stay on track.
                  </div>
                ) : (
                  goals.map((g) => {
                    const todayStr = new Date().toDateString();
                    const todaySecs = recentSessions
                      .filter(
                        (s) =>
                          s.category.toLowerCase() === g.target_category.toLowerCase() &&
                          new Date(s.started_at).toDateString() === todayStr
                      )
                      .reduce((acc, s) => acc + s.actual_secs, 0);
                    const todayMins = Math.floor(todaySecs / 60);
                    return (
                      <div
                        key={g.id}
                        className={`goal-card${g.is_active ? "" : " inactive"}`}
                      >
                        <div className="goal-card-top">
                          <div className="goal-info">
                            <div className="goal-title">{g.title}</div>
                            {g.description && (
                              <div className="goal-desc">{g.description}</div>
                            )}
                          </div>
                          <div className="goal-card-actions">
                            <label
                              className="pill-switch-wrap"
                              title={g.is_active ? "Goal active" : "Goal paused"}
                            >
                              <input
                                type="checkbox"
                                className="pill-switch-input"
                                checked={g.is_active}
                                onChange={(e) => onToggleGoal(g.id, e.target.checked)}
                              />
                              <span className="pill-switch-track" />
                            </label>
                            <button
                              type="button"
                              className="icon-btn"
                              title={`Start ${g.default_minutes}m ${g.title}`}
                              onClick={() =>
                                onQuickStart(
                                  g.target_category,
                                  g.title,
                                  g.default_minutes
                                )
                              }
                            >
                              <PlayIcon size={12} />
                            </button>
                            <button
                              type="button"
                              className="icon-btn danger"
                              title="Delete goal"
                              onClick={() => onDeleteGoal(g.id)}
                            >
                              <TrashIcon size={12} />
                            </button>
                          </div>
                        </div>

                        <div className="goal-card-footer">
                          <div className="goal-tags">
                            <span className={`goal-tag cat-${g.target_category.toLowerCase()}`}>
                              {g.target_category} · {g.default_minutes}m
                            </span>
                            <span className="goal-tag deter">
                              Deters: {g.deter_categories.join(", ")}
                            </span>
                          </div>
                          <span className="goal-progress-chip">
                            {todayMins} / {g.default_minutes}m today
                          </span>
                        </div>
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          </div>
        </div>
      ) : (
        /* ── Settings Page (Preferences + Ignored Tasks & Screentime) ── */
        <div className="settings-page">
          <div className="dash-card dash-settings-prefs">
            <div className="card-header compact">
              <div className="card-title-group">
                <SettingsIcon size={15} />
                <h2>App Behavior</h2>
              </div>
              {onReplayOnboarding && (
                <button
                  type="button"
                  className="dash-secondary-btn small"
                  onClick={onReplayOnboarding}
                >
                  Replay Onboarding Tour
                </button>
              )}
            </div>
            <div className="prefs-row">
              <label className="pref-item">
                <span className="pill-switch-wrap">
                  <input
                    type="checkbox"
                    className="pill-switch-input"
                    checked={closeToTray}
                    onChange={(e) => onToggleCloseToTray(e.target.checked)}
                  />
                  <span className="pill-switch-track" />
                </span>
                <div>
                  <div className="pref-title">Minimize to system tray on close</div>
                  <div className="pref-sub">
                    Keep tracking app &amp; website usage in the background when the window is closed
                  </div>
                </div>
              </label>

              <label className="pref-item">
                <span className="pill-switch-wrap">
                  <input
                    type="checkbox"
                    className="pill-switch-input"
                    checked={autostart}
                    onChange={(e) => onToggleAutostart(e.target.checked)}
                  />
                  <span className="pill-switch-track" />
                </span>
                <div>
                  <div className="pref-title">Open on Windows startup</div>
                  <div className="pref-sub">
                    Automatically launch the release build of OneDay when you sign in
                  </div>
                </div>
              </label>

              <label className="pref-item">
                <span className="pill-switch-wrap">
                  <input
                    type="checkbox"
                    className="pill-switch-input"
                    checked={hideIslandGaming}
                    onChange={(e) =>
                      onToggleHideIslandGaming &&
                      onToggleHideIslandGaming(e.target.checked)
                    }
                  />
                  <span className="pill-switch-track" />
                </span>
                <div>
                  <div className="pref-title">Hide timer island while Gaming</div>
                  <div className="pref-sub">
                    Keep the corner island hidden during Gaming sessions (reminders still surface when time is up)
                  </div>
                </div>
              </label>

              <label className="pref-item">
                <span className="pill-switch-wrap">
                  <input
                    type="checkbox"
                    className="pill-switch-input"
                    checked={soundReminders}
                    onChange={(e) =>
                      onToggleSoundReminders &&
                      onToggleSoundReminders(e.target.checked)
                    }
                  />
                  <span className="pill-switch-track" />
                </span>
                <div>
                  <div className="pref-title">Soft chime on break time up</div>
                  <div className="pref-sub">
                    Play a gentle two-tone chime when Gaming or Chilling time finishes (Ctrl+Shift+Space opens Quick Start anytime)
                  </div>
                </div>
              </label>

              <label className="pref-item">
                <span className="pill-switch-wrap">
                  <input
                    type="checkbox"
                    className="pill-switch-input"
                    checked={telemetryEnabled}
                    onChange={(e) =>
                      onToggleTelemetry && onToggleTelemetry(e.target.checked)
                    }
                  />
                  <span className="pill-switch-track" />
                </span>
                <div>
                  <div className="pref-title">Anonymous usage telemetry</div>
                  <div className="pref-sub">
                    Share coarse app version &amp; feature counts via Aptabase (never window titles, URLs, or personal data)
                  </div>
                </div>
              </label>
            </div>
          </div>

          <div className="settings-grid settings-grid-4">
            <section className="dash-col">
              <div className="dash-card dash-card-grow">
                <div className="card-header">
                  <div className="card-title-group">
                    <ShieldAlertIcon size={16} />
                    <h2>Distracting Apps &amp; Sites</h2>
                  </div>
                  <span className="muted-count">{distractingItems.length} blocked</span>
                </div>
                <p className="section-desc">
                  Opening any app or site below during a focus session prompts you to close it, allow it for the session, or snooze.
                </p>
                <form
                  className="local-task-form"
                  onSubmit={async (e) => {
                    e.preventDefault();
                    if (!newDistractName.trim()) return;
                    await onAddDistractingItem(newDistractName.trim());
                    setNewDistractName("");
                  }}
                >
                  <input
                    className="dash-input"
                    placeholder="e.g. instagram.com or valorant.exe"
                    value={newDistractName}
                    onChange={(e) => setNewDistractName(e.target.value)}
                    maxLength={80}
                  />
                  <button
                    type="submit"
                    className="dash-primary-btn"
                    disabled={!newDistractName.trim()}
                  >
                    <PlusIcon size={13} />
                  </button>
                </form>
                <div className="upcoming-list">
                  {distractingItems.map((name) => (
                    <div key={name} className="upcoming-item">
                      <div className="upcoming-body">
                        <div className="upcoming-title">{name}</div>
                      </div>
                      <button
                        type="button"
                        className="upcoming-ignore-btn"
                        title="Remove from distracting list"
                        onClick={() => onRemoveDistractingItem(name)}
                      >
                        <XIcon size={12} />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </section>

            <section className="dash-col">
              <div className="dash-card dash-card-grow">
                <div className="card-header">
                  <div className="card-title-group">
                    <GlobeIcon size={16} />
                    <h2>Neutral / Utility Apps</h2>
                  </div>
                  <span className="muted-count">{neutralItems.length} neutral</span>
                </div>
                <p className="section-desc">
                  Tracked in screen time without counting against your focus score.
                </p>
                <form
                  className="local-task-form"
                  onSubmit={async (e) => {
                    e.preventDefault();
                    if (!newNeutralName.trim() || !onAddNeutralItem) return;
                    await onAddNeutralItem(newNeutralName.trim());
                    setNewNeutralName("");
                  }}
                >
                  <input
                    className="dash-input"
                    placeholder="e.g. WindowsTerminal.exe or google.com"
                    value={newNeutralName}
                    onChange={(e) => setNewNeutralName(e.target.value)}
                    maxLength={80}
                  />
                  <button
                    type="submit"
                    className="dash-primary-btn"
                    disabled={!newNeutralName.trim()}
                  >
                    <PlusIcon size={13} />
                  </button>
                </form>
                <div className="upcoming-list">
                  {neutralItems.length === 0 ? (
                    <div className="empty-state">No custom neutral apps added.</div>
                  ) : (
                    neutralItems.map((name) => (
                      <div key={name} className="upcoming-item">
                        <div className="upcoming-body">
                          <div className="upcoming-title">{name}</div>
                        </div>
                        <button
                          type="button"
                          className="upcoming-ignore-btn"
                          title="Remove from neutral list"
                          onClick={() => onRemoveNeutralItem && onRemoveNeutralItem(name)}
                        >
                          <XIcon size={12} />
                        </button>
                      </div>
                    ))
                  )}
                </div>
              </div>
            </section>

            <section className="dash-col">
              <div className="dash-card dash-card-grow">
                <div className="card-header">
                  <div className="card-title-group">
                    <CalendarIcon size={16} />
                    <h2>Ignored Tasks &amp; Events</h2>
                  </div>
                  <span className="muted-count">{ignoredUpcoming.length} ignored</span>
                </div>
                <p className="section-desc">
                  Remove an item below to bring it back to your Google Tasks &amp; Calendar list.
                </p>
                <div className="upcoming-list">
                  {ignoredUpcoming.length === 0 ? (
                    <div className="empty-state">No ignored tasks or calendar events.</div>
                  ) : (
                    ignoredUpcoming.map((item) => (
                      <div key={item.item_id} className="upcoming-item">
                        <div className="upcoming-body">
                          <div className="ignored-title-row">
                            <span className="upcoming-title">
                              {item.title || item.item_id}
                            </span>
                            {item.source && (
                              <span className={`source-tag ${item.source}`}>
                                {item.source === "task" ? "Task" : "Calendar"}
                              </span>
                            )}
                          </div>
                        </div>
                        <button
                          type="button"
                          className="dash-secondary-btn small"
                          onClick={() => onRestoreUpcoming(item.item_id)}
                        >
                          Restore
                        </button>
                      </div>
                    ))
                  )}
                </div>
              </div>
            </section>

            <section className="dash-col">
              <div className="dash-card dash-card-grow">
                <div className="card-header">
                  <div className="card-title-group">
                    <ClockOffIcon size={16} />
                    <h2>Ignored Screentime Apps</h2>
                  </div>
                  <span className="muted-count">{ignoredScreentime.length} ignored</span>
                </div>
                <p className="section-desc">
                  Apps or websites hidden from Today&apos;s App &amp; Web Time. Remove any entry to track it on the dashboard again.
                </p>
                <div className="upcoming-list">
                  {ignoredScreentime.length === 0 ? (
                    <div className="empty-state">No ignored apps or websites.</div>
                  ) : (
                    ignoredScreentime.map((app) => (
                      <div key={app.exe_name} className="upcoming-item">
                        <div className="upcoming-body">
                          <div className="upcoming-title">{app.exe_name}</div>
                        </div>
                        <button
                          type="button"
                          className="dash-secondary-btn small"
                          onClick={() => onRestoreScreentime(app.exe_name)}
                        >
                          Restore
                        </button>
                      </div>
                    ))
                  )}
                </div>
              </div>
            </section>

            <section className="dash-col">
              <div className="dash-card">
                <div className="card-header">
                  <div className="card-title-group">
                    <TrashIcon size={16} />
                    <h2>Phone Screen Time</h2>
                  </div>
                </div>
                <p className="section-desc">
                  Remove all phone app usage data synced to this PC. You can re-sync anytime from the Android app.
                </p>
                {!confirmForgetPhone ? (
                  <button
                    type="button"
                    className="dash-secondary-btn small"
                    onClick={() => setConfirmForgetPhone(true)}
                  >
                    Forget phone screen time
                  </button>
                ) : (
                  <div className="oauth-form" style={{ gap: 8 }}>
                    <p className="setup-hint" style={{ margin: 0 }}>
                      Are you sure? This deletes all synced phone screen time from this PC.
                    </p>
                    <div className="form-actions">
                      <button
                        type="button"
                        className="dash-primary-btn"
                        style={{ background: "#B91C1C" }}
                        onClick={async () => {
                          await onClearPhoneUsage?.();
                          setConfirmForgetPhone(false);
                        }}
                      >
                        Yes, forget
                      </button>
                      <button
                        type="button"
                        className="dash-secondary-btn small"
                        onClick={() => setConfirmForgetPhone(false)}
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </section>
          </div>
        </div>
      )}
    </div>
  );
}
