import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Dashboard } from "./components/Dashboard";
import { IntentPicker } from "./components/IntentPicker";
import { TimerPill } from "./components/TimerPill";
import { NudgeCard } from "./components/NudgeCard";
import { BlockerCard } from "./components/BlockerCard";
import { OnboardingTour } from "./components/OnboardingTour";
import { readLastIntent, saveLastIntent } from "./lastIntent";
import type {
  AppMode,
  DailyTodo,
  ExtensionStatus,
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
} from "./types";

const DEFAULT_GOOGLE_STATUS: GoogleStatus = {
  connected: false,
  backend_url: "https://oneday-backend.mathew2103.workers.dev",
  user_email: null,
  is_dev: false,
};

function playGentleChime() {
  try {
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const now = ctx.currentTime;
    const notes = [523.25, 659.25]; // soft C5 -> E5
    notes.forEach((freq, i) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, now + i * 0.16);
      gain.gain.setValueAtTime(0.001, now + i * 0.16);
      gain.gain.exponentialRampToValueAtTime(0.07, now + i * 0.16 + 0.04);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + i * 0.16 + 0.55);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + i * 0.16);
      osc.stop(now + i * 0.16 + 0.6);
    });
    window.setTimeout(() => ctx.close().catch(() => {}), 1200);
  } catch {
    // ignore audio errors
  }
}

export default function App() {
  const [mode, setMode] = useState<AppMode>("dashboard");
  const [isFadingOut, setIsFadingOut] = useState(false);
  const transitionSeqRef = useRef(0);
  const transitioningRef = useRef(false);
  const modeRef = useRef<AppMode>("dashboard");
  modeRef.current = mode;

  const [sessionState, setSessionState] = useState<SessionState | null>(null);
  const [nudgeReason, setNudgeReason] = useState<
    "distraction" | "afk" | "time-up" | null
  >(null);
  const [timeUpMinutes, setTimeUpMinutes] = useState<number>(0);
  const [offendingApp, setOffendingApp] = useState<string>("");

  const [googleStatus, setGoogleStatus] = useState<GoogleStatus>(
    DEFAULT_GOOGLE_STATUS
  );
  const [upcomingItems, setUpcomingItems] = useState<UpcomingItem[]>([]);
  const [dailyTodos, setDailyTodos] = useState<DailyTodo[]>([]);
  const [loadingGoogle, setLoadingGoogle] = useState(false);
  const [googleError, setGoogleError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const sessionStateRef = useRef<SessionState | null>(null);
  sessionStateRef.current = sessionState;

  const [goals, setGoals] = useState<LongTermGoal[]>([]);
  const [recentSessions, setRecentSessions] = useState<SessionSummary[]>([]);
  const [todayUsage, setTodayUsage] = useState<TodayUsageReport | null>(null);
  const [phoneUsage, setPhoneUsage] = useState<PhoneUsageReport | null>(null);
  const [localSyncInfo, setLocalSyncInfo] = useState<LocalSyncInfo | null>(null);
  const [ignoredUpcoming, setIgnoredUpcoming] = useState<IgnoredUpcomingItem[]>([]);
  const [ignoredScreentime, setIgnoredScreentime] = useState<IgnoredScreentimeApp[]>([]);
  const [distractingItems, setDistractingItems] = useState<string[]>([]);
  const [neutralItems, setNeutralItems] = useState<string[]>([]);
  const [blockerTarget, setBlockerTarget] = useState<{
    target: string;
    isWebsite: boolean;
  } | null>(null);
  // Remember where the blocker interrupted us so dismissing it does not
  // silently dump a dashboard/picker user back into the pill.
  const blockerReturnModeRef = useRef<AppMode>("timer-pill");
  const [autostart, setAutostart] = useState<boolean>(true);
  const [closeToTray, setCloseToTray] = useState<boolean>(true);
  const [hideIslandGaming, setHideIslandGaming] = useState<boolean>(false);
  const [soundReminders, setSoundReminders] = useState<boolean>(true);
  // Telemetry is opt-in: new users stay off until they tick the onboarding box.
  const [telemetryEnabled, setTelemetryEnabled] = useState<boolean>(false);
  const [extensionConnected, setExtensionConnected] = useState<boolean>(false);
  const soundRemindersRef = useRef<boolean>(true);
  soundRemindersRef.current = soundReminders;
  const hiddenForGamingRef = useRef<boolean>(false);
  const [showOnboarding, setShowOnboarding] = useState<boolean>(false);
  const [onboardingTab, setOnboardingTab] = useState<"overview" | "sessions" | "goals">("overview");
  const [pickerPrefill, setPickerPrefill] = useState<{
    category: string;
    label: string;
  } | null>(null);

  const refreshDashboardData = useCallback(async () => {
    try {
      const [
        gStatus,
        goalList,
        sessions,
        usage,
        ignUpcoming,
        ignApps,
        distracting,
        neutral,
        items,
        todos,
        phoneRep,
        syncInfo,
        autoEnabled,
        trayEnabled,
        hideGamingEnabled,
        soundEnabled,
        telemetryVal,
        extStatus,
        onboarded,
      ] = await Promise.all([
        invoke<GoogleStatus>("get_google_status"),
        invoke<LongTermGoal[]>("get_goals"),
        invoke<SessionSummary[]>("get_recent_sessions"),
        invoke<TodayUsageReport>("get_today_usage"),
        invoke<IgnoredUpcomingItem[]>("get_ignored_upcoming_items"),
        invoke<IgnoredScreentimeApp[]>("get_ignored_screentime_apps"),
        invoke<string[]>("get_distracting_items"),
        invoke<string[]>("get_neutral_items").catch(() => [] as string[]),
        invoke<UpcomingItem[]>("get_upcoming_items").catch((err) => {
          setGoogleError(String(err));
          return [] as UpcomingItem[];
        }),
        invoke<DailyTodo[]>("get_daily_todos").catch(() => [] as DailyTodo[]),
        invoke<PhoneUsageReport>("get_phone_usage").catch(() => null),
        invoke<LocalSyncInfo>("get_local_sync_info").catch(() => null),
        invoke<boolean>("get_autostart"),
        invoke<boolean>("get_close_to_tray"),
        invoke<boolean>("get_hide_island_gaming").catch(() => false),
        invoke<boolean>("get_sound_reminders").catch(() => true),
        invoke<boolean>("get_telemetry_enabled").catch(() => false),
        invoke<ExtensionStatus>("get_extension_status").catch(() => ({
          connected: false,
          last_seen_secs: null,
        })),
        invoke<boolean>("get_onboarding_completed"),
      ]);
      setGoogleStatus(gStatus);
      setGoals(goalList);
      setRecentSessions(sessions);
      setTodayUsage(usage);
      setIgnoredUpcoming(ignUpcoming);
      setIgnoredScreentime(ignApps);
      setDistractingItems(distracting);
      setNeutralItems(neutral);
      setUpcomingItems(items);
      setDailyTodos(todos);
      if (phoneRep) setPhoneUsage(phoneRep);
      if (syncInfo) setLocalSyncInfo(syncInfo);
      setAutostart(autoEnabled);
      setCloseToTray(trayEnabled);
      setHideIslandGaming(hideGamingEnabled);
      setSoundReminders(soundEnabled);
      // Explicit opt-in: until the user has completed onboarding (and ticked
      // the consent box), keep telemetry off even if the backend default is on.
      let effectiveTelemetry = telemetryVal;
      if (!onboarded) {
        setShowOnboarding(true);
        if (telemetryVal) {
          effectiveTelemetry = false;
          invoke("set_telemetry_enabled", { enabled: false }).catch(() => {});
        }
      }
      setTelemetryEnabled(effectiveTelemetry);
      setExtensionConnected(extStatus.connected);
      if (!gStatus.connected) {
        setGoogleError(null);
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
        | "resize_window_nudge"
        | "resize_window_blocker",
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
        // Only the picker auto-collapses into the pill. The dashboard must
        // stay usable while a session is running (otherwise the 1s tick yanks
        // the user back to the pill).
        if (modeRef.current === "intent-picker") {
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
      if (modeRef.current !== "timer-pill") return;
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

    const p6 = listen<{ target: string; is_website: boolean }>(
      "blocker-prompt",
      (ev) => {
        const prev = modeRef.current;
        blockerReturnModeRef.current =
          prev === "dashboard" || prev === "intent-picker" ? prev : "timer-pill";
        setBlockerTarget({
          target: ev.payload.target,
          isWebsite: ev.payload.is_website,
        });
        transitionTo("blocker-card", "resize_window_blocker");
      }
    );

    const p7 = listen<{ category: string; minutes: number }>(
      "session-time-up",
      async (ev) => {
        if (soundRemindersRef.current) {
          playGentleChime();
        }
        setTimeUpMinutes(ev.payload.minutes);
        setNudgeReason("time-up");

        // Passive reminder: never force the window into the foreground, and
        // never reveal a hidden Gaming island. If the pill is not visible we
        // only chime (a notification plugin is a follow-up).
        if (hiddenForGamingRef.current) return;
        if (modeRef.current !== "timer-pill") return;
        const visible = await getCurrentWindow().isVisible().catch(() => true);
        if (!visible) return;
        transitionTo("nudge-card", "resize_window_nudge");
      }
    );

    const p8 = listen("collapse-to-island", () => {
      transitionTo("timer-pill", "resize_window_pill");
    });

    const p9 = listen("phone-usage-updated", () => {
      invoke<PhoneUsageReport>("get_phone_usage")
        .then((rep) => setPhoneUsage(rep))
        .catch(() => {});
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
      p6.then((f) => f());
      p7.then((f) => f());
      p8.then((f) => f());
      p9.then((f) => f());
    };
  }, [refreshDashboardData, transitionTo]);

  // Hide floating island completely during Gaming sessions if enabled
  useEffect(() => {
    const shouldHide =
      hideIslandGaming &&
      mode === "timer-pill" &&
      sessionState?.kind === "Active" &&
      sessionState.intent_category === "Gaming";

    if (shouldHide && !hiddenForGamingRef.current) {
      hiddenForGamingRef.current = true;
      getCurrentWindow().hide().catch(() => {});
    } else if (!shouldHide && hiddenForGamingRef.current) {
      hiddenForGamingRef.current = false;
      getCurrentWindow().show().catch(() => {});
    }
  }, [hideIslandGaming, mode, sessionState]);

  // Periodically refresh Today's App Time & extension status while the Dashboard is open
  useEffect(() => {
    if (mode !== "dashboard") return;
    const id = window.setInterval(() => {
      invoke<TodayUsageReport>("get_today_usage")
        .then(setTodayUsage)
        .catch(() => {});
      invoke<ExtensionStatus>("get_extension_status")
        .then((s) => setExtensionConnected(s.connected))
        .catch(() => {});
    }, 5000);
    return () => clearInterval(id);
  }, [mode]);

  const handleStart = useCallback(
    async (category: string, label: string, targetMinutes: number) => {
      saveLastIntent({ category, label, minutes: targetMinutes });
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

  // Time-up default: keep the session alive. Ten more minutes is the least
  // destructive action; ending the session is now the secondary choice.
  const handleKeepGoing = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      await invoke("extend_target", { minutes: 10 }).catch(() => {});
      setNudgeReason(null);
    });
  }, [transitionTo]);

  const handleSwitchChilling = useCallback(async () => {
    await transitionTo("timer-pill", "resize_window_pill", async () => {
      setNudgeReason(null);
      await invoke("switch_to_chilling").catch(() => {});
    });
  }, [transitionTo]);

  const returnAfterBlocker = useCallback(async () => {
    if (blockerReturnModeRef.current === "dashboard") {
      await transitionTo("dashboard", "resize_window_dashboard", () =>
        refreshDashboardData()
      );
    } else if (blockerReturnModeRef.current === "intent-picker") {
      await transitionTo("intent-picker", "resize_window_intent");
    } else {
      await transitionTo("timer-pill", "resize_window_pill");
    }
  }, [refreshDashboardData, transitionTo]);

  // Snooze is no longer fixed at 5 minutes. The nudge/blocker cards offer
  // 15m / 30m / rest-of-session; the backend silences every prompt source.
  const handleSnooze = useCallback(
    async (minutes: number) => {
      setNudgeReason(null);
      setBlockerTarget(null);
      await invoke("snooze_minutes", { minutes }).catch(() => {});
      await returnAfterBlocker();
    },
    [returnAfterBlocker]
  );

  // "Allow this app/site for the rest of the session" — implemented as a
  // targeted snooze that expires when the current session should be over.
  const sessionAllowMinutes = useCallback(() => {
    if (sessionState?.kind === "Active" && sessionState.target_minutes > 0) {
      const remaining = Math.ceil(
        (sessionState.target_minutes * 60 - sessionState.elapsed_seconds) / 60
      );
      return Math.max(5, remaining + 1);
    }
    return 90;
  }, [sessionState]);

  const handleAllowForSession = useCallback(async () => {
    await invoke("snooze_minutes", { minutes: sessionAllowMinutes() }).catch(
      () => {}
    );
    setBlockerTarget(null);
    setNudgeReason(null);
    await returnAfterBlocker();
  }, [returnAfterBlocker, sessionAllowMinutes]);

  // "Never nudge/block this again": drop it from the distracting list and mark
  // it neutral so screen time does not count it as a failure either.
  const handleNeverNudge = useCallback(
    async (target: string) => {
      const name = target.trim();
      if (name) {
        await invoke<string[]>("remove_distracting_item", { name })
          .then(setDistractingItems)
          .catch(() => {});
        await invoke<string[]>("add_neutral_item", { name })
          .then(setNeutralItems)
          .catch(() => {});
        const usage = await invoke<TodayUsageReport>("get_today_usage").catch(
          () => null
        );
        if (usage) setTodayUsage(usage);
      }
      setBlockerTarget(null);
      setNudgeReason(null);
      await returnAfterBlocker();
    },
    [returnAfterBlocker]
  );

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

  const handleReturnToPill = useCallback(() => {
    transitionTo("timer-pill", "resize_window_pill");
  }, [transitionTo]);

  // Esc never destroys anything: it just returns an overlay or picker cleanly.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (modeRef.current === "blocker-card") {
        e.preventDefault();
        setBlockerTarget(null);
        returnAfterBlocker();
      } else if (modeRef.current === "nudge-card") {
        e.preventDefault();
        handleCollapse();
      } else if (modeRef.current === "intent-picker") {
        e.preventDefault();
        if (sessionStateRef.current?.kind === "Active") {
          transitionTo("timer-pill", "resize_window_pill");
        } else {
          transitionTo("dashboard", "resize_window_dashboard", () => {
            refreshDashboardData();
          });
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleCollapse, refreshDashboardData, returnAfterBlocker, transitionTo]);

  // ── Dashboard handlers ────────────────────────────────────────────────────

  const runAction = useCallback(async (fn: () => Promise<void>) => {
    try {
      setActionError(null);
      await fn();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  const handleToggleAutostart = useCallback(
    async (enabled: boolean) => {
      await runAction(async () => {
        const res = await invoke<boolean>("set_autostart", { enabled });
        setAutostart(res);
      });
    },
    [runAction]
  );

  const handleToggleCloseToTray = useCallback(async (enabled: boolean) => {
    const res = await invoke<boolean>("set_close_to_tray", { enabled });
    setCloseToTray(res);
  }, []);

  const handleToggleHideIslandGaming = useCallback(async (enabled: boolean) => {
    const res = await invoke<boolean>("set_hide_island_gaming", { enabled });
    setHideIslandGaming(res);
  }, []);

  const handleToggleSoundReminders = useCallback(async (enabled: boolean) => {
    const res = await invoke<boolean>("set_sound_reminders", { enabled });
    setSoundReminders(res);
  }, []);

  const handleToggleTelemetry = useCallback(async (enabled: boolean) => {
    const res = await invoke<boolean>("set_telemetry_enabled", { enabled });
    setTelemetryEnabled(res);
  }, []);

  const handleSaveGoogleConfig = useCallback(async (backendUrl: string) => {
    setGoogleError(null);
    await invoke("save_google_config", { backendUrl });
    const status = await invoke<GoogleStatus>("get_google_status");
    setGoogleStatus(status);
    if (!status.connected) {
      setUpcomingItems([]);
    }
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
    const [status, items] = await Promise.all([
      invoke<GoogleStatus>("get_google_status"),
      invoke<UpcomingItem[]>("get_upcoming_items").catch(() => [] as UpcomingItem[]),
    ]);
    setGoogleStatus(status);
    setUpcomingItems(items);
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

  const handleAddLocalTask = useCallback(
    async (title: string, category: string) => {
      await runAction(async () => {
        const created = await invoke<UpcomingItem>("add_local_task", {
          title,
          category,
        });
        setUpcomingItems((prev) => {
          const next = [created, ...prev];
          invoke("save_upcoming_order", {
            order: next.map((i) => i.id),
          }).catch(() => {});
          return next;
        });
      });
    },
    [runAction]
  );

  const handleRefreshDailyTodos = useCallback(async () => {
    const todos = await invoke<DailyTodo[]>("get_daily_todos").catch(
      () => [] as DailyTodo[]
    );
    setDailyTodos(todos);
  }, []);

  const handleAddDailyTodo = useCallback(
    async (title: string, category: string, isRecurring: boolean) => {
      await runAction(async () => {
        await invoke<DailyTodo>("add_daily_todo", {
          title,
          category,
          isRecurring,
        });
        const todos = await invoke<DailyTodo[]>("get_daily_todos");
        setDailyTodos(todos);
      });
    },
    [runAction]
  );

  const handleToggleDailyTodo = useCallback(
    async (id: number) => {
      await runAction(async () => {
        await invoke<DailyTodo>("toggle_daily_todo", { id });
        const todos = await invoke<DailyTodo[]>("get_daily_todos");
        setDailyTodos(todos);
      });
    },
    [runAction]
  );

  const handleDeleteDailyTodo = useCallback(
    async (id: number) => {
      await runAction(async () => {
        await invoke("delete_daily_todo", { id });
        setDailyTodos((prev) => prev.filter((t) => t.id !== id));
      });
    },
    [runAction]
  );

  const handleClearPhoneUsage = useCallback(async () => {
    await runAction(async () => {
      await invoke("clear_phone_usage");
      setPhoneUsage(null);
    });
  }, [runAction]);

  const handleAddDistractingItem = useCallback(
    async (name: string) => {
      await runAction(async () => {
        const updated = await invoke<string[]>("add_distracting_item", { name });
        setDistractingItems(updated);
      });
    },
    [runAction]
  );

  const handleRemoveDistractingItem = useCallback(
    async (name: string) => {
      await runAction(async () => {
        const updated = await invoke<string[]>("remove_distracting_item", { name });
        setDistractingItems(updated);
      });
    },
    [runAction]
  );

  const handleAddNeutralItem = useCallback(
    async (name: string) => {
      await runAction(async () => {
        const updated = await invoke<string[]>("add_neutral_item", { name });
        setNeutralItems(updated);
        const usage = await invoke<TodayUsageReport>("get_today_usage").catch(() => null);
        if (usage) setTodayUsage(usage);
      });
    },
    [runAction]
  );

  const handleRemoveNeutralItem = useCallback(
    async (name: string) => {
      await runAction(async () => {
        const updated = await invoke<string[]>("remove_neutral_item", { name });
        setNeutralItems(updated);
        const usage = await invoke<TodayUsageReport>("get_today_usage").catch(() => null);
        if (usage) setTodayUsage(usage);
      });
    },
    [runAction]
  );

  const handleRenameSession = useCallback(
    async (sessionId: number, label: string) => {
      await runAction(async () => {
        await invoke("rename_session", { sessionId, label });
        const sessions = await invoke<SessionSummary[]>("get_recent_sessions").catch(() => null);
        if (sessions) setRecentSessions(sessions);
      });
    },
    [runAction]
  );

  const handleCloseDistractingTarget = useCallback(async () => {
    const t = blockerTarget?.target;
    if (t) {
      await invoke("close_distracting_target", { target: t }).catch(() => {});
    }
    setBlockerTarget(null);
    setNudgeReason(null);
    await returnAfterBlocker();
  }, [blockerTarget, returnAfterBlocker]);

  const handleChillFromBlocker = useCallback(async () => {
    const t = blockerTarget?.target;
    setBlockerTarget(null);
    await handleStart("Chilling", t || "Chilling", 25);
  }, [blockerTarget, handleStart]);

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

  const handleFinishOnboarding = useCallback(async () => {
    setShowOnboarding(false);
    setOnboardingTab("overview");
    await invoke("set_onboarding_completed", { completed: true }).catch(() => {});
  }, []);

  useEffect(() => {
    if (!showOnboarding) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      handleFinishOnboarding();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleFinishOnboarding, showOnboarding]);

  const handleReplayOnboarding = useCallback(() => {
    setOnboardingTab("overview");
    setShowOnboarding(true);
  }, []);

  const hasWebsitesTracked = Boolean(
    todayUsage?.apps.some((a) => !a.exe_name.toLowerCase().endsWith(".exe") && a.exe_name.includes("."))
  );

  const isCentered = mode === "intent-picker" || mode === "dashboard";

  return (
    <div
      className={`app-root ${isCentered ? "centered" : "top-right"}${
        isFadingOut ? " fading-out" : ""
      }`}
    >
      {mode === "dashboard" && (
        <>
          <Dashboard
            sessionState={sessionState}
            actionError={actionError}
            onClearActionError={() => setActionError(null)}
            googleStatus={googleStatus}
            upcomingItems={upcomingItems}
            loadingGoogle={loadingGoogle}
            googleError={googleError}
            goals={goals}
            recentSessions={recentSessions}
            todayUsage={todayUsage}
            phoneUsage={phoneUsage}
            localSyncInfo={localSyncInfo}
            ignoredUpcoming={ignoredUpcoming}
            ignoredScreentime={ignoredScreentime}
            distractingItems={distractingItems}
            neutralItems={neutralItems}
            autostart={autostart}
            closeToTray={closeToTray}
            hideIslandGaming={hideIslandGaming}
            soundReminders={soundReminders}
            telemetryEnabled={telemetryEnabled}
            extensionConnected={extensionConnected}
            forcedTab={showOnboarding ? onboardingTab : undefined}
            onReplayOnboarding={handleReplayOnboarding}
            onToggleAutostart={handleToggleAutostart}
            onToggleCloseToTray={handleToggleCloseToTray}
            onToggleHideIslandGaming={handleToggleHideIslandGaming}
            onToggleSoundReminders={handleToggleSoundReminders}
            onToggleTelemetry={handleToggleTelemetry}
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
            onAddDistractingItem={handleAddDistractingItem}
            onRemoveDistractingItem={handleRemoveDistractingItem}
            onAddNeutralItem={handleAddNeutralItem}
            onRemoveNeutralItem={handleRemoveNeutralItem}
            onRenameSession={handleRenameSession}
            onReorderUpcoming={handleReorderUpcoming}
            onAddLocalTask={handleAddLocalTask}
            dailyTodos={dailyTodos}
            onAddDailyTodo={handleAddDailyTodo}
            onToggleDailyTodo={handleToggleDailyTodo}
            onDeleteDailyTodo={handleDeleteDailyTodo}
            onClearPhoneUsage={handleClearPhoneUsage}
            onOpenPicker={handleOpenPicker}
            onQuickStart={handleStart}
            onTogglePause={handleTogglePause}
            onEndSession={handleEndSession}
            onReturnToPill={handleReturnToPill}
            preferredMinutes={readLastIntent()?.minutes ?? 25}
          />
          {showOnboarding && (
            <OnboardingTour
              hasWebsitesTracked={hasWebsitesTracked}
              telemetryEnabled={telemetryEnabled}
              onToggleTelemetry={handleToggleTelemetry}
              onStepTabChange={setOnboardingTab}
              onFinish={handleFinishOnboarding}
            />
          )}
        </>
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
          isIdle={sessionState?.kind !== "Active"}
          state={
            sessionState?.kind === "Active"
              ? sessionState
              : {
                  kind: "Active",
                  intent_category: "Building",
                  task_label: "",
                  target_minutes: 0,
                  elapsed_seconds: 0,
                  is_paused: false,
                }
          }
          onEndSession={handleEndSession}
          onTogglePause={handleTogglePause}
          onExtendTarget={handleExtendTarget}
          onSwitchCategory={(cat) => {
            if (sessionState?.kind === "Active") {
              handleSwitchCategory(cat);
            } else {
              handleStart(cat, "", 25);
            }
          }}
          onStartFocus={() => handleOpenPicker()}
          onOpenDashboard={handleOpenDashboard}
          onHideToTray={() => {
            getCurrentWindow().hide().catch(() => {});
          }}
          dailyTodos={dailyTodos}
          onAddDailyTodo={handleAddDailyTodo}
          onToggleDailyTodo={handleToggleDailyTodo}
          onDeleteDailyTodo={handleDeleteDailyTodo}
          onRefreshDailyTodos={handleRefreshDailyTodos}
          onStartTodoFocus={(todo) =>
            handleStart(todo.category, todo.title, readLastIntent()?.minutes ?? 25)
          }
        />
      )}

      {mode === "nudge-card" && (
        <NudgeCard
          reason={nudgeReason}
          offendingApp={offendingApp}
          category={
            sessionState?.kind === "Active" ? sessionState.intent_category : ""
          }
          timeUpMinutes={timeUpMinutes}
          onBackToWork={handleBackToWork}
          onKeepGoing={handleKeepGoing}
          onEndSession={handleEndSession}
          onSwitchChilling={handleSwitchChilling}
          onSnooze={handleSnooze}
          onAllowForSession={handleAllowForSession}
          onClose={handleCollapse}
        />
      )}

      {mode === "blocker-card" && blockerTarget && (
        <BlockerCard
          target={blockerTarget.target}
          isWebsite={blockerTarget.isWebsite}
          suggestedTask={
            upcomingItems[0]?.title || goals.find((g) => g.is_active)?.title
          }
          onCloseTarget={handleCloseDistractingTarget}
          onSnooze={handleSnooze}
          onAllowForSession={handleAllowForSession}
          onNeverNudge={() => handleNeverNudge(blockerTarget.target)}
          onChillMode={handleChillFromBlocker}
        />
      )}
    </div>
  );
}
