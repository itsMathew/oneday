import { useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  GoogleStatus,
  IgnoredScreentimeApp,
  IgnoredUpcomingItem,
  LongTermGoal,
  SessionSummary,
  TodayUsageReport,
  UpcomingItem,
} from "../types";
import {
  ArrowRightIcon,
  CalendarIcon,
  CheckIcon,
  CheckSquareIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  ClockIcon,
  ClockOffIcon,
  FocusIcon,
  GlobeIcon,
  GripVerticalIcon,
  MinimizeIcon,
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
  googleStatus: GoogleStatus;
  upcomingItems: UpcomingItem[];
  loadingGoogle: boolean;
  googleError: string | null;
  goals: LongTermGoal[];
  recentSessions: SessionSummary[];
  todayUsage: TodayUsageReport | null;
  ignoredUpcoming: IgnoredUpcomingItem[];
  ignoredScreentime: IgnoredScreentimeApp[];
  autostart: boolean;
  onToggleAutostart: (enabled: boolean) => void;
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
  onReorderUpcoming: (reordered: UpcomingItem[]) => Promise<void>;
  onOpenPicker: (prefill?: { category: string; label: string }) => void;
  onQuickStart: (category: string, label: string, minutes: number) => void;
}

function formatDuration(secs: number): string {
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  const rem = m % 60;
  return rem > 0 ? `${h}h ${rem}m` : `${h}h`;
}

export function Dashboard({
  googleStatus,
  upcomingItems,
  loadingGoogle,
  googleError,
  goals,
  recentSessions,
  todayUsage,
  ignoredUpcoming,
  ignoredScreentime,
  autostart,
  onToggleAutostart,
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
  onReorderUpcoming,
  onOpenPicker,
  onQuickStart,
}: Props) {
  const [activeTab, setActiveTab] = useState<"overview" | "goals" | "settings">("overview");
  const [draggedIdx, setDraggedIdx] = useState<number | null>(null);
  const [dragOverIdx, setDragOverIdx] = useState<number | null>(null);

  const moveUpcomingItem = (fromIdx: number, toIdx: number) => {
    if (toIdx < 0 || toIdx >= upcomingItems.length || fromIdx === toIdx) return;
    const next = [...upcomingItems];
    const [moved] = next.splice(fromIdx, 1);
    next.splice(toIdx, 0, moved);
    onReorderUpcoming(next);
  };
  const [showBackendConfig, setShowBackendConfig] = useState(false);
  const [backendUrl, setBackendUrl] = useState(
    googleStatus.backend_url || "http://127.0.0.1:8787"
  );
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
      await onSaveGoogleConfig(backendUrl.trim() || "http://127.0.0.1:8787");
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

  return (
    <div className="dashboard">
      {/* ── Top Titlebar ── */}
      <header className="dash-header" data-tauri-drag-region>
        <div className="dash-brand" data-tauri-drag-region>
          <div className="picker-badge">
            <FocusIcon size={16} />
          </div>
          <div data-tauri-drag-region>
            <h1 className="dash-title" data-tauri-drag-region>
              One Day
            </h1>
            <p className="dash-subtitle" data-tauri-drag-region>
              Plan your session &amp; protect long-term goals
            </p>
          </div>

          <nav className="dash-nav">
            <button
              type="button"
              className={`dash-nav-btn${activeTab === "overview" ? " active" : ""}`}
              onClick={() => setActiveTab("overview")}
            >
              Overview
            </button>
            <button
              type="button"
              className={`dash-nav-btn${activeTab === "goals" ? " active" : ""}`}
              onClick={() => setActiveTab("goals")}
            >
              <span>Long-Term Goals</span>
            </button>
            <button
              type="button"
              className={`dash-nav-btn${activeTab === "settings" ? " active" : ""}`}
              onClick={() => setActiveTab("settings")}
            >
              <span>Settings</span>
            </button>
          </nav>
        </div>

        <div className="dash-header-actions">
          <label className="autostart-toggle" title="Open One Day automatically when Windows starts">
            <input
              type="checkbox"
              checked={autostart}
              onChange={(e) => onToggleAutostart(e.target.checked)}
            />
            <span>Open on boot</span>
          </label>

          <button
            type="button"
            className="dash-primary-btn"
            onClick={() => onOpenPicker()}
          >
            <span>Start Focus</span>
            <ArrowRightIcon size={14} />
          </button>

          <div className="win-controls">
            <button
              type="button"
              className="win-btn"
              title="Minimize"
              onClick={() => win.minimize().catch(() => {})}
            >
              <MinimizeIcon size={13} />
            </button>
            <button
              type="button"
              className="win-btn close"
              title="Close"
              onClick={() => win.close().catch(() => {})}
            >
              <XIcon size={13} />
            </button>
          </div>
        </div>
      </header>

      {/* ── Page Content ── */}
      {activeTab === "overview" ? (
        <div className="dash-grid">
          {/* ── Left Column: Google Tasks & Calendar ── */}
          <section className="dash-col">
            <div className="dash-card dash-card-grow">
            <div className="card-header">
              <div className="card-title-group">
                <CalendarIcon size={16} />
                <h2>Google Tasks &amp; Calendar</h2>
              </div>
              <div className="card-actions">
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
                    className="icon-btn"
                    title="Configure Hono Backend URL"
                    onClick={() => setShowBackendConfig((v) => !v)}
                  >
                    <SettingsIcon size={13} />
                  </button>
                )}
              </div>
            </div>

            {googleStatus.user_email && googleStatus.connected && (
              <div className="google-account-bar">
                <span className="status-dot connected" />
                <span>Connected as {googleStatus.user_email}</span>
              </div>
            )}

            {googleError && <div className="dash-error">{googleError}</div>}

            {(!googleStatus.connected || showBackendConfig) && (
              <div className="google-setup-box">
                {showBackendConfig ? (
                  <div className="oauth-form">
                    <p className="setup-hint">
                      Hono OAuth Backend URL (defaults to <code>http://127.0.0.1:8787</code>):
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
                        {savingConfig ? "Saving..." : "Save Backend URL"}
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
                ) : (
                  <div className="connect-prompt">
                    <p className="setup-hint">
                      Sign in with Google via your Hono backend ({googleStatus.backend_url}) to sync pending Tasks and Calendar events.
                    </p>
                    <div className="oauth-btn-row">
                      <button
                        type="button"
                        className="dash-primary-btn"
                        disabled={loadingGoogle}
                        onClick={() => onConnectGoogle()}
                      >
                        {loadingGoogle ? "Waiting for browser..." : "Connect Google Account"}
                      </button>
                      <button
                        type="button"
                        className="dash-secondary-btn"
                        onClick={() => setShowBackendConfig(true)}
                      >
                        Backend URL
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )}

            {googleStatus.connected && !showBackendConfig && (
              <div className="upcoming-list">
                {loadingGoogle && upcomingItems.length === 0 ? (
                  <div className="empty-state">Syncing tasks &amp; calendar...</div>
                ) : upcomingItems.length === 0 ? (
                  <div className="empty-state">
                    No pending tasks or upcoming events in the next 7 days.
                  </div>
                ) : (
                  upcomingItems.map((item, idx) => (
                    <div
                      key={item.id}
                      draggable
                      onDragStart={() => setDraggedIdx(idx)}
                      onDragOver={(e) => {
                        e.preventDefault();
                        if (dragOverIdx !== idx) setDragOverIdx(idx);
                      }}
                      onDrop={(e) => {
                        e.preventDefault();
                        if (draggedIdx !== null) {
                          moveUpcomingItem(draggedIdx, idx);
                        }
                        setDraggedIdx(null);
                        setDragOverIdx(null);
                      }}
                      onDragEnd={() => {
                        setDraggedIdx(null);
                        setDragOverIdx(null);
                      }}
                      className={`upcoming-item${
                        draggedIdx === idx ? " dragging" : ""
                      }${dragOverIdx === idx && draggedIdx !== idx ? " drag-over" : ""}`}
                    >
                      <span className="upcoming-grip" title="Drag to reorder">
                        <GripVerticalIcon size={12} />
                      </span>
                      <div className="upcoming-icon">
                        {item.source === "task" ? (
                          <CheckSquareIcon size={14} />
                        ) : (
                          <CalendarIcon size={14} />
                        )}
                      </div>
                      <div className="upcoming-body">
                        <div className="upcoming-title">{item.title}</div>
                        <div className="upcoming-meta">
                          <span className={`source-tag ${item.source}`}>
                            {item.source === "task" ? "Task" : "Calendar"}
                          </span>
                          <span>{item.when_label}</span>
                        </div>
                      </div>
                      <div className="upcoming-actions">
                        <div className="upcoming-move-btns">
                          <button
                            type="button"
                            className="upcoming-move-btn"
                            title="Move up"
                            disabled={idx === 0}
                            onClick={() => moveUpcomingItem(idx, idx - 1)}
                          >
                            <ChevronUpIcon size={11} />
                          </button>
                          <button
                            type="button"
                            className="upcoming-move-btn"
                            title="Move down"
                            disabled={idx === upcomingItems.length - 1}
                            onClick={() => moveUpcomingItem(idx, idx + 1)}
                          >
                            <ChevronDownIcon size={11} />
                          </button>
                        </div>
                        <button
                          type="button"
                          className="pick-item-btn"
                          title="Pick this task for your focus session"
                          onClick={() =>
                            onOpenPicker({
                              category: item.suggested_category,
                              label: item.title,
                            })
                          }
                        >
                          <span>Pick</span>
                          <ArrowRightIcon size={12} />
                        </button>
                        <button
                          type="button"
                          className="upcoming-ignore-btn"
                          title="Ignore this item"
                          onClick={() => onIgnoreUpcoming(item)}
                        >
                          <XIcon size={12} />
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        </section>

        {/* ── Right Column: Today's App Time + Recent Sessions ── */}
        <section className="dash-col">
          <div className="dash-card dash-card-grow">
            <div className="card-header compact">
              <div className="card-title-group">
                <ClockIcon size={15} />
                <h2>Today&apos;s App &amp; Web Time</h2>
              </div>
              <span className="local-badge" title="Stored locally in SQLite only; ready for LAN P2P sync">
                Local only · LAN-ready
              </span>
            </div>

            {!todayUsage || todayUsage.apps.length === 0 ? (
              <div className="empty-state compact">
                App &amp; website time is being tracked locally as you work.
              </div>
            ) : (
              <>
                {(() => {
                  const topApp = todayUsage.apps[0];
                  const activeGoal = goals.find((g) => g.is_active);
                  const reclaimableSecs = todayUsage.non_productive_secs;
                  const topDistraction = todayUsage.apps.find(
                    (a) => a.leisure_secs + a.distracted_secs > 0
                  );
                  const pendingTask = upcomingItems[0];

                  return (
                    <div className="usage-insight-box">
                      <div className="usage-summary-row">
                        <span className="usage-pill-stat">
                          Most time: <strong>{topApp.exe_name}</strong> ({formatDuration(topApp.total_secs)})
                        </span>
                        <span className="usage-pill-stat productive">
                          Productive: {formatDuration(todayUsage.productive_secs)}
                        </span>
                      </div>

                      {reclaimableSecs >= 60 && (activeGoal || pendingTask) && (
                        <div className="what-could-do">
                          <ShieldAlertIcon size={14} className="what-icon" />
                          <div className="what-text">
                            You spent{" "}
                            <strong>{formatDuration(reclaimableSecs)}</strong>{" "}
                            {topDistraction
                              ? `mostly in ${topDistraction.exe_name}`
                              : "unassigned / leisure"}
                            .{" "}
                            {activeGoal ? (
                              <>
                                That could have been{" "}
                                <strong>
                                  {(
                                    reclaimableSecs /
                                    Math.max(1, activeGoal.default_minutes * 60)
                                  ).toFixed(1)}
                                  × {activeGoal.title}
                                </strong>
                                {pendingTask
                                  ? ` or "${pendingTask.title}"`
                                  : ""}
                                .
                              </>
                            ) : pendingTask ? (
                              <>
                                You could have tackled{" "}
                                <strong>{pendingTask.title}</strong>.
                              </>
                            ) : null}
                          </div>
                          {activeGoal && (
                            <button
                              type="button"
                              className="what-cta"
                              onClick={() =>
                                onQuickStart(
                                  activeGoal.target_category,
                                  activeGoal.title,
                                  activeGoal.default_minutes
                                )
                              }
                            >
                              Do now
                            </button>
                          )}
                        </div>
                      )}
                    </div>
                  );
                })()}

                <div className="usage-bars">
                  {todayUsage.apps.map((app) => {
                    const maxSecs = todayUsage.apps[0].total_secs || 1;
                    const pct = Math.max(4, Math.round((app.total_secs / maxSecs) * 100));
                    const isProd = app.productive_secs >= app.leisure_secs + app.distracted_secs;
                    const isWebsite = !app.exe_name.toLowerCase().endsWith(".exe");
                    const isExplicitProd = app.is_productive_override === true;
                    return (
                      <div key={app.exe_name} className="usage-bar-row">
                        <div className="usage-bar-meta">
                          {isWebsite && <GlobeIcon size={12} className="usage-web-icon" />}
                          <span className="usage-exe">{app.exe_name}</span>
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
                              <CheckIcon size={11} />
                            </button>
                            <button
                              type="button"
                              className="usage-icon-btn ignore-toggle"
                              title="Ignore from screentime"
                              onClick={() => onIgnoreScreentime(app.exe_name)}
                            >
                              <ClockOffIcon size={11} />
                            </button>
                          </div>
                          <span className="usage-time">{formatDuration(app.total_secs)}</span>
                        </div>
                        <div className="usage-track">
                          <div
                            className={`usage-fill ${isProd ? "prod" : "nonprod"}`}
                            style={{ width: `${pct}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </>
            )}
          </div>

          {/* ── Recent Sessions Strip ── */}
          <div className="dash-card dash-recent">
            <div className="card-header compact">
              <div className="card-title-group">
                <h2>Recent Sessions</h2>
              </div>
              <span className="muted-count">{recentSessions.length} logged</span>
            </div>
            {recentSessions.length === 0 ? (
              <div className="empty-state compact">No sessions logged yet.</div>
            ) : (
              <div className="recent-list">
                {recentSessions.slice(0, 4).map((s) => (
                  <div key={s.id} className="recent-row">
                    <span className={`cat-dot cat-${s.category.toLowerCase()}`} />
                    <span className="recent-cat">{s.category}</span>
                    <span className="recent-label">
                      {s.label || "Untitled session"}
                    </span>
                    <span className="recent-dur">
                      {formatDuration(s.actual_secs)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
      </div>
      ) : activeTab === "goals" ? (
        /* ── Dedicated Long-Term Goals Page ── */
        <div className="goals-page">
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
                  goals.map((g) => (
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
                          <span className="goal-tag">
                            {g.target_category} · {g.default_minutes}m
                          </span>
                          <span className="goal-tag deter">
                            Deters: {g.deter_categories.join(", ")}
                          </span>
                        </div>
                        <label className="goal-switch">
                          <input
                            type="checkbox"
                            checked={g.is_active}
                            onChange={(e) => onToggleGoal(g.id, e.target.checked)}
                          />
                          <span>{g.is_active ? "Active" : "Paused"}</span>
                        </label>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        </div>
      ) : (
        /* ── Settings Page (Ignored Tasks & Screentime + Preferences) ── */
        <div className="dash-grid">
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
                        <div className="upcoming-title">
                          {item.title || item.item_id}
                        </div>
                        <div className="upcoming-meta">
                          {item.source && (
                            <span className={`source-tag ${item.source}`}>
                              {item.source === "task" ? "Task" : "Calendar"}
                            </span>
                          )}
                          <span>Hidden from picker &amp; dashboard</span>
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
                        <div className="upcoming-meta">Hidden from screentime</div>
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
        </div>
      )}
    </div>
  );
}
