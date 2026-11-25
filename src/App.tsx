import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Dashboard } from "./components/Dashboard";
import { IntentPicker } from "./components/IntentPicker";
import { TimerPill } from "./components/TimerPill";
import { NudgeCard } from "./components/NudgeCard";
import type {
  AppMode,
  GoogleStatus,
  IgnoredScreentimeApp,
  IgnoredUpcomingItem,
  LongTermGoal,
  SessionState,
  SessionSummary,
  TodayUsageReport,
  UpcomingItem,
} from "./types";

const DEFAULT_GOOGLE_STATUS: GoogleStatus = {
  connected: false,
  backend_url: "http://127.0.0.1:8787",
  user_email: null,
};

export default function App() {
  const [mode, setMode] = useState<AppMode>("dashboard");
  const [isFadingOut, setIsFadingOut] = useState(false);
  const transitionSeqRef = useRef(0);
  const transitioningRef = useRef(false);
  const modeRef = useRef<AppMode>("dashboard");
  modeRef.current = mode;

  const [sessionState, setSessionState] = useState<SessionState | null>(null);
  const [nudgeReason, setNudgeReason] = useState<"distraction" | "afk" | null>(
    null
  );
  const [offendingApp, setOffendingApp] = useState<string>("");

  const [googleStatus, setGoogleStatus] = useState<GoogleStatus>(
    DEFAULT_GOOGLE_STATUS
  );
  const [upcomingItems, setUpcomingItems] = useState<UpcomingItem[]>([]);
  const [loadingGoogle, setLoadingGoogle] = useState(false);
  const [googleError, setGoogleError] = useState<string | null>(null);

  const [goals, setGoals] = useState<LongTermGoal[]>([]);
  const [recentSessions, setRecentSessions] = useState<SessionSummary[]>([]);
  const [todayUsage, setTodayUsage] = useState<TodayUsageReport | null>(null);
  const [ignoredUpcoming, setIgnoredUpcoming] = useState<IgnoredUpcomingItem[]>([]);
  const [ignoredScreentime, setIgnoredScreentime] = useState<IgnoredScreentimeApp[]>([]);
  const [autostart, setAutostart] = useState<boolean>(true);
  const [pickerPrefill, setPickerPrefill] = useState<{
    category: string;
    label: string;
  } | null>(null);

  const refreshDashboardData = useCallback(async () => {
    try {
      const [gStatus, goalList, sessions, usage, ignUpcoming, ignApps, autoEnabled] =
        await Promise.all([
          invoke<GoogleStatus>("get_google_status"),
          invoke<LongTermGoal[]>("get_goals"),
          invoke<SessionSummary[]>("get_recent_sessions"),
          invoke<TodayUsageReport>("get_today_usage"),
          invoke<IgnoredUpcomingItem[]>("get_ignored_upcoming_items"),
          invoke<IgnoredScreentimeApp[]>("get_ignored_screentime_apps"),
          invoke<boolean>("get_autostart"),
        ]);
      setGoogleStatus(gStatus);
      setGoals(goalList);
      setRecentSessions(sessions);
      setTodayUsage(usage);
      setIgnoredUpcoming(ignUpcoming);
      setIgnoredScreentime(ignApps);
      setAutostart(autoEnabled);

      if (gStatus.connected) {
        setLoadingGoogle(true);
        setGoogleError(null);
        try {
          const items = await invoke<UpcomingItem[]>("get_upcoming_items");
          setUpcomingItems(items);
        } catch (err) {
          setGoogleError(String(err));
        } finally {
          setLoadingGoogle(false);
        }
      } else {
        setUpcomingItems([]);
      }
    } catch {
      // ignore initial load errors
    }
  }, []);

  const transitionTo = useCallback(
    async (
      nextMode: AppMode,
      resizeCmd:
        | "resize_window_dashboard"
        | "resize_window_intent"
        | "resize_window_pill"
        | "resize_window_nudge",
      beforeSwitch?: () => Promise<void> | void
    ) => {
      const seq = ++transitionSeqRef.current;
      transitioningRef.current = true;
      setIsFadingOut(true);

      await new Promise((r) => setTimeout(r, 145));
      if (transitionSeqRef.current !== seq) return;

      try {
        if (beforeSwitch) {
          await beforeSwitch();
        }
        await invoke(resizeCmd).catch(() => {});
      } finally {
        if (transitionSeqRef.current === seq) {
          setMode(nextMode);
          // Wait one frame so the new view mounts before fading back in
          requestAnimationFrame(() => {
            if (transitionSeqRef.current === seq) {
              setIsFadingOut(false);
              transitioningRef.current = false;
            }
          });
        }
      }
    },
    []
  );

  useEffect(() => {
    refreshDashboardData();

    // ── Listen for state updates from backend ────────────────────────────
    const p1 = listen<SessionState>("session-state-update", (ev) => {
      setSessionState(ev.payload);
      if (transitioningRef.current) return;

      if (ev.payload.kind === "Active") {
        if (modeRef.current === "intent-picker" || modeRef.current === "dashboard") {
          transitionTo("timer-pill", "resize_window_pill");
        }
      } else if (ev.payload.kind === "Unassigned") {
        if (modeRef.current !== "dashboard") {
          transitionTo("dashboard", "resize_window_dashboard", () => {
            refreshDashboardData();
          });
        }
      }
    });

    const p2 = listen<{ offending_app: string }>("distraction-alert", (ev) => {
      setOffendingApp(ev.payload.offending_app);
      setNudgeReason("distraction");
      transitionTo("nudge-card", "resize_window_nudge");
    });

    const p3 = listen("afk-resumed", () => {
      setNudgeReason("afk");
      transitionTo("nudge-card", "resize_window_nudge");
    });

    const p4 = listen("show-intent-picker", () => {
      setPickerPrefill(null);
      transitionTo("intent-picker", "resize_window_intent", () => {
        refreshDashboardData();
      });
    });

    const p5 = listen("show-dashboard", () => {
      transitionTo("dashboard", "resize_window_dashboard", () => {
        refreshDashboardData();
      });
    });

    // Pull current state on mount
    invoke<SessionState>("get_session_state")
      .then((state) => {
        setSessionState(state);
        if (state.kind === "Active") {
          setMode("timer-pill");
          invoke("resize_window_pill").catch(() => {});
        } else {
          setMode("dashboard");
          invoke("resize_window_dashboard").catch(() => {});
        }
      })
      .catch(() => {});

    return () => {
      p1.then((f) => f());
      p2.then((f) => f());
      p3.then((f) => f());
      p4.then((f) => f());
      p5.then((f) => f());
    };
  }, [refreshDashboardData, transitionTo]);

  // Periodically refresh Today's App Time while the Dashboard is open
  useEffect(() => {
    if (mode !== "dashboard") return;
    const id = window.setInterval(() => {
      invoke<TodayUsageReport>("get_today_usage")
        .then(setTodayUsage)
        .catch(() => {});
    }, 5000);
    return () => clearInterval(id);
  }, [mode]);

  const handleStart = useCallback(
    async (category: string, label: string, targetMinutes: number) => {
      await transitionTo("timer-pill", "resize_window_pill", async () => {
        await invoke("start_session", { category, label, targetMinutes });
        setPickerPrefill(null);
      });
    },
    [transitionTo]
  );

  const handleCollapse = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      setNudgeReason(null);
      await invoke("dismiss_nudge").catch(() => {});
    });
  }, [transitionTo]);

  const handleBackToWork = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      setNudgeReason(null);
      await invoke("dismiss_nudge").catch(() => {});
    });
  }, [transitionTo]);

  const handleSwitchChilling = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      setNudgeReason(null);
      await invoke("switch_to_chilling").catch(() => {});
    });
  }, [transitionTo]);

  const handleSnooze = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      setNudgeReason(null);
      await invoke("snooze_minutes", { minutes: 5 }).catch(() => {});
      await invoke("dismiss_nudge").catch(() => {});
    });
  }, [transitionTo]);

  const handleSwitchCategory = useCallback(async (category: string) => {
    await invoke("switch_category", { category }).catch(() => {});
  }, []);

  const handleTogglePause = useCallback(async () => {
    await invoke("toggle_pause").catch(() => {});
  }, []);

  const handleExtendTarget = useCallback(async (minutes: number = 5) => {
    await invoke("extend_target", { minutes }).catch(() => {});
  }, []);

  const handleEndSession = useCallback(async () => {
    await transitionTo("dashboard", "resize_window_dashboard", async () => {
      await invoke("stop_session").catch(() => {});
      refreshDashboardData();
    });
  }, [refreshDashboardData, transitionTo]);

  // ── Dashboard handlers ────────────────────────────────────────────────────

  const handleToggleAutostart = useCallback(async (enabled: boolean) => {
    const res = await invoke<boolean>("set_autostart", { enabled });
    setAutostart(res);
  }, []);

  const handleSaveGoogleConfig = useCallback(async (backendUrl: string) => {
    setGoogleError(null);
    await invoke("save_google_config", { backendUrl });
    const status = await invoke<GoogleStatus>("get_google_status");
    setGoogleStatus(status);
  }, []);

  const handleConnectGoogle = useCallback(async () => {
    setLoadingGoogle(true);
    setGoogleError(null);
    try {
      const status = await invoke<GoogleStatus>("connect_google");
      setGoogleStatus(status);
      const items = await invoke<UpcomingItem[]>("get_upcoming_items");
      setUpcomingItems(items);
    } catch (err) {
      setGoogleError(String(err));
    } finally {
      setLoadingGoogle(false);
    }
  }, []);

  const handleDisconnectGoogle = useCallback(async () => {
    await invoke("disconnect_google");
    const status = await invoke<GoogleStatus>("get_google_status");
    setGoogleStatus(status);
    setUpcomingItems([]);
    setGoogleError(null);
  }, []);

  const handleRefreshUpcoming = useCallback(async () => {
    setLoadingGoogle(true);
    setGoogleError(null);
    try {
      const items = await invoke<UpcomingItem[]>("get_upcoming_items");
      setUpcomingItems(items);
    } catch (err) {
      setGoogleError(String(err));
    } finally {
      setLoadingGoogle(false);
    }
  }, []);

  const handleAddGoal = useCallback(
    async (
      title: string,
      description: string,
      targetCategory: string,
      deterCategories: string[],
      defaultMinutes: number
    ) => {
      const created = await invoke<LongTermGoal>("add_goal", {
        title,
        description,
        targetCategory,
        deterCategories,
        defaultMinutes,
      });
      setGoals((prev) => [created, ...prev]);
    },
    []
  );

  const handleToggleGoal = useCallback(async (id: number, isActive: boolean) => {
    await invoke("toggle_goal", { id, isActive });
    setGoals((prev) =>
      prev.map((g) => (g.id === id ? { ...g, is_active: isActive } : g))
    );
  }, []);

  const handleDeleteGoal = useCallback(async (id: number) => {
    await invoke("remove_goal", { id });
    setGoals((prev) => prev.filter((g) => g.id !== id));
  }, []);

  const handleToggleAppProductive = useCallback(
    async (exeName: string, isProductive: boolean | null) => {
      await invoke("set_app_productive", { exeName, isProductive });
      const usage = await invoke<TodayUsageReport>("get_today_usage");
      setTodayUsage(usage);
    },
    []
  );

  const handleIgnoreUpcoming = useCallback(async (item: UpcomingItem) => {
    await invoke("dismiss_upcoming_item", {
      itemId: item.id,
      title: item.title,
      source: item.source,
    });
    setUpcomingItems((prev) => prev.filter((i) => i.id !== item.id));
    const ign = await invoke<IgnoredUpcomingItem[]>("get_ignored_upcoming_items");
    setIgnoredUpcoming(ign);
  }, []);

  const handleRestoreUpcoming = useCallback(async (itemId: string) => {
    await invoke("restore_upcoming_item", { itemId });
    setIgnoredUpcoming((prev) => prev.filter((i) => i.item_id !== itemId));
    if (googleStatus.connected) {
      const items = await invoke<UpcomingItem[]>("get_upcoming_items");
      setUpcomingItems(items);
    }
  }, [googleStatus.connected]);

  const handleIgnoreScreentime = useCallback(async (exeName: string) => {
    await invoke("ignore_screentime_app", { exeName });
    const [usage, ign] = await Promise.all([
      invoke<TodayUsageReport>("get_today_usage"),
      invoke<IgnoredScreentimeApp[]>("get_ignored_screentime_apps"),
    ]);
    setTodayUsage(usage);
    setIgnoredScreentime(ign);
  }, []);

  const handleRestoreScreentime = useCallback(async (exeName: string) => {
    await invoke("restore_screentime_app", { exeName });
    const [usage, ign] = await Promise.all([
      invoke<TodayUsageReport>("get_today_usage"),
      invoke<IgnoredScreentimeApp[]>("get_ignored_screentime_apps"),
    ]);
    setTodayUsage(usage);
    setIgnoredScreentime(ign);
  }, []);

  const handleReorderUpcoming = useCallback(async (reordered: UpcomingItem[]) => {
    setUpcomingItems(reordered);
    await invoke("save_upcoming_order", {
      order: reordered.map((i) => i.id),
    }).catch(() => {});
  }, []);

  const handleOpenPicker = useCallback(
    (prefill?: { category: string; label: string }) => {
      transitionTo("intent-picker", "resize_window_intent", () => {
        setPickerPrefill(prefill ?? null);
      });
    },
    [transitionTo]
  );

  const handleOpenDashboard = useCallback(() => {
    transitionTo("dashboard", "resize_window_dashboard", () => {
      refreshDashboardData();
    });
  }, [refreshDashboardData, transitionTo]);

  const isCentered = mode === "intent-picker" || mode === "dashboard";

  return (
    <div
      className={`app-root ${isCentered ? "centered" : "top-right"}${
        isFadingOut ? " fading-out" : ""
      }`}
    >
      {mode === "dashboard" && (
        <Dashboard
          googleStatus={googleStatus}
          upcomingItems={upcomingItems}
          loadingGoogle={loadingGoogle}
          googleError={googleError}
          goals={goals}
          recentSessions={recentSessions}
          todayUsage={todayUsage}
          ignoredUpcoming={ignoredUpcoming}
          ignoredScreentime={ignoredScreentime}
          autostart={autostart}
          onToggleAutostart={handleToggleAutostart}
          onSaveGoogleConfig={handleSaveGoogleConfig}
          onConnectGoogle={handleConnectGoogle}
          onDisconnectGoogle={handleDisconnectGoogle}
          onRefreshUpcoming={handleRefreshUpcoming}
          onAddGoal={handleAddGoal}
          onToggleGoal={handleToggleGoal}
          onDeleteGoal={handleDeleteGoal}
          onToggleAppProductive={handleToggleAppProductive}
          onIgnoreUpcoming={handleIgnoreUpcoming}
          onRestoreUpcoming={handleRestoreUpcoming}
          onIgnoreScreentime={handleIgnoreScreentime}
          onRestoreScreentime={handleRestoreScreentime}
          onReorderUpcoming={handleReorderUpcoming}
          onOpenPicker={handleOpenPicker}
          onQuickStart={handleStart}
        />
      )}

      {mode === "intent-picker" && (
        <IntentPicker
          upcomingItems={upcomingItems}
          goals={goals}
          prefill={pickerPrefill}
          onStart={handleStart}
          onOpenDashboard={handleOpenDashboard}
        />
      )}

      {mode === "timer-pill" && (
        <TimerPill
          state={
            sessionState?.kind === "Active"
              ? sessionState
              : {
                  kind: "Active",
                  intent_category: "Building",
                  task_label: "",
                  target_minutes: 25,
                  elapsed_seconds: 0,
                  is_paused: false,
                }
          }
          onEndSession={handleEndSession}
          onTogglePause={handleTogglePause}
          onExtendTarget={handleExtendTarget}
          onSwitchCategory={handleSwitchCategory}
        />
      )}

      {mode === "nudge-card" && (
        <NudgeCard
          reason={nudgeReason}
          offendingApp={offendingApp}
          category={
            sessionState?.kind === "Active" ? sessionState.intent_category : ""
          }
          onBackToWork={handleBackToWork}
          onSwitchChilling={handleSwitchChilling}
          onSnooze={handleSnooze}
          onClose={handleCollapse}
        />
      )}
    </div>
  );
}
