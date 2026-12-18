import { useState, useRef, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import logoUrl from "../../Logo SVG.svg";
import type { DailyTodo, SessionState } from "../types";
import {
  HammerIcon,
  BookOpenIcon,
  GamepadIcon,
  CoffeeIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  HomeIcon,
  XIcon,
  CheckIcon,
  CheckSquareIcon,
  RefreshIcon,
} from "./Icons";

interface Props {
  isIdle?: boolean;
  state: SessionState & { kind: "Active" };
  onEndSession: () => void;
  onTogglePause: () => void;
  onExtendTarget: (minutes?: number) => void;
  onSwitchCategory: (category: string) => void;
  onStartFocus?: () => void;
  onOpenDashboard?: () => void;
  onHideToTray?: () => void;
  dailyTodos?: DailyTodo[];
  onAddDailyTodo?: (title: string, category: string, isRecurring: boolean) => Promise<void>;
  onToggleDailyTodo?: (id: number) => Promise<void>;
  onDeleteDailyTodo?: (id: number) => Promise<void>;
  onRefreshDailyTodos?: () => Promise<void>;
  onStartTodoFocus?: (todo: DailyTodo) => void;
}

function formatTime(seconds: number): string {
  const m = Math.floor(seconds / 60).toString().padStart(2, "0");
  const s = (seconds % 60).toString().padStart(2, "0");
  return `${m}:${s}`;
}

const CATEGORY_CONFIG: Record<
  string,
  {
    color: string;
    bg: string;
    border: string;
    icon: React.ComponentType<{ size?: number; className?: string }>;
  }
> = {
  Building: {
    color: "#15803D",
    bg: "#ECFDF3",
    border: "#BBF7D0",
    icon: HammerIcon,
  },
  Learning: {
    color: "#1D4ED8",
    bg: "#EFF6FF",
    border: "#BFDBFE",
    icon: BookOpenIcon,
  },
  Gaming: {
    color: "#7E22CE",
    bg: "#FAF5FF",
    border: "#E9D5FF",
    icon: GamepadIcon,
  },
  Chilling: {
    color: "#C2410C",
    bg: "#FFF7ED",
    border: "#FED7AA",
    icon: CoffeeIcon,
  },
};

const CATEGORIES = [
  { id: "Building", label: "Building", icon: HammerIcon },
  { id: "Learning", label: "Learning", icon: BookOpenIcon },
  { id: "Gaming",   label: "Gaming",   icon: GamepadIcon },
  { id: "Chilling", label: "Chilling", icon: CoffeeIcon },
];

export function TimerPill({
  isIdle = false,
  state,
  onEndSession,
  onTogglePause,
  onExtendTarget,
  onSwitchCategory,
  onStartFocus,
  onOpenDashboard,
  onHideToTray,
  dailyTodos = [],
  onAddDailyTodo,
  onToggleDailyTodo,
  onDeleteDailyTodo,
  onRefreshDailyTodos,
  onStartTodoFocus,
}: Props) {
  const [isHovered, setIsHovered] = useState(false);
  const [addedFeedback, setAddedFeedback] = useState(false);
  const [showTodos, setShowTodos] = useState(false);
  const [todoTitle, setTodoTitle] = useState("");
  const [todoRecurring, setTodoRecurring] = useState(true);
  const leaveTimerRef = useRef<number | null>(null);
  const collapseRegionTimerRef = useRef<number | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const clearHoverTimers = () => {
    if (leaveTimerRef.current !== null) {
      clearTimeout(leaveTimerRef.current);
      leaveTimerRef.current = null;
    }
    if (collapseRegionTimerRef.current !== null) {
      clearTimeout(collapseRegionTimerRef.current);
      collapseRegionTimerRef.current = null;
    }
  };

  const isPaused = Boolean(state.is_paused);
  const currentCategory = state.intent_category;
  const theme = CATEGORY_CONFIG[currentCategory] ?? {
    color: "#655D4F",
    bg: "#F4EFE6",
    border: "#E6DFD2",
    icon: HammerIcon,
  };
  const ActiveIcon = theme.icon;

  const elapsed = state.elapsed_seconds;
  const target = state.target_minutes * 60;
  const progress = target > 0 ? Math.min(elapsed / target, 1) : 0;
  const strokeOffset = 87.96 * (1 - progress);

  const expandPill = () => {
    // Cancel any pending leave/region-collapse timers so a quick re-enter
    // can't clip the window back to the collapsed region mid-hover.
    clearHoverTimers();
    // Expand hit-test region immediately (0ms, no OS window move/resize, zero blink)
    invoke("set_pill_region_expanded").catch(() => {});
    setIsHovered(true);
  };

  const scheduleCollapse = () => {
    clearHoverTimers();
    leaveTimerRef.current = window.setTimeout(() => {
      leaveTimerRef.current = null;
      // Keyboard focus keeps the pill open even if the mouse leaves, but a
      // mouse click that leaves focus on a button should still collapse.
      const focused = document.activeElement;
      const isTextInput =
        focused instanceof HTMLInputElement ||
        focused instanceof HTMLTextAreaElement ||
        focused instanceof HTMLSelectElement;
      const keyboardFocus =
        focused instanceof HTMLElement &&
        (isTextInput || focused.matches(":focus-visible"));
      if (keyboardFocus && containerRef.current?.contains(focused)) return;
      setIsHovered(false);
      // Wait for CSS morph contraction animation (260ms) before clipping hit-test region
      collapseRegionTimerRef.current = window.setTimeout(() => {
        collapseRegionTimerRef.current = null;
        setShowTodos(false);
        invoke("set_pill_region_collapsed").catch(() => {});
      }, 260);
    }, 180);
  };

  const handleMouseEnter = () => expandPill();
  const handleMouseLeave = () => scheduleCollapse();

  const handleAddFiveMinutes = () => {
    onExtendTarget(5);
    setAddedFeedback(true);
    window.setTimeout(() => setAddedFeedback(false), 1200);
  };

  const pendingTodosCount = dailyTodos.filter((t) => !t.is_done_today).length;

  const handleToggleTodosView = (e: React.MouseEvent) => {
    e.stopPropagation();
    const next = !showTodos;
    setShowTodos(next);
    if (next) {
      onRefreshDailyTodos?.().catch(() => {});
    }
  };

  const handleAddTodoSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (!todoTitle.trim() || !onAddDailyTodo) return;
    const cat =
      !isIdle && (currentCategory === "Building" || currentCategory === "Learning")
        ? currentCategory
        : "Building";
    await onAddDailyTodo(todoTitle.trim(), cat, todoRecurring);
    setTodoTitle("");
  };

  useEffect(() => {
    const win = getCurrentWindow();
    let saveTimer: number | null = null;
    const unlistenPromise = win.onMoved(() => {
      if (saveTimer) clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        invoke("save_pill_position").catch(() => {});
      }, 250);
    });
    return () => {
      clearHoverTimers();
      if (saveTimer) clearTimeout(saveTimer);
      unlistenPromise.then((u) => u());
    };
  }, []);

  const handleHeaderPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const startX = e.clientX;
    const startY = e.clientY;
    let started = false;

    const onMove = (ev: PointerEvent) => {
      if (started) return;
      if (Math.hypot(ev.clientX - startX, ev.clientY - startY) > 4) {
        started = true;
        cleanup();
        getCurrentWindow()
          .startDragging()
          .then(() => invoke("save_pill_position").catch(() => {}))
          .catch(() => {});
      }
    };

    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", cleanup);
      window.removeEventListener("pointercancel", cleanup);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", cleanup);
    window.addEventListener("pointercancel", cleanup);
  };

  return (
    <div
      ref={containerRef}
      className={`pill-morph-container ${isHovered ? "expanded" : "collapsed"}${
        isHovered && showTodos ? " todos-view" : ""
      }`}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onPointerDown={() => {
        if (!isHovered) expandPill();
      }}
      onFocus={expandPill}
      onBlur={(e) => {
        if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
        scheduleCollapse();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape" && isHovered) {
          e.stopPropagation();
          e.preventDefault();
          setIsHovered(false);
          containerRef.current?.blur();
          invoke("set_pill_region_collapsed").catch(() => {});
        } else if (
          (e.key === "Enter" || e.key === " ") &&
          e.target === e.currentTarget
        ) {
          e.preventDefault();
          expandPill();
        }
      }}
      tabIndex={0}
      role="group"
      aria-label={
        isIdle
          ? "Focus timer. Press Enter to show quick actions."
          : `${currentCategory} focus timer, ${formatTime(elapsed)}. Press Enter to show controls.`
      }
    >
      {/* ── Top Header Row (Always rendered, morphs smoothly; drag to move) ── */}
      <div
        className="morph-header"
        onPointerDown={handleHeaderPointerDown}
        title={
          isIdle
            ? "No active session — hover for quick actions or drag to move"
            : `${currentCategory} (${formatTime(elapsed)}) — drag to move`
        }
      >
        <div className="morph-gauge-wrapper">
          <svg
            className="morph-gauge-svg"
            width="36"
            height="36"
            viewBox="0 0 36 36"
          >
            <circle cx="18" cy="18" r="14" className="gauge-track" />
            <circle
              cx="18"
              cy="18"
              r="14"
              className="gauge-fill"
              style={{
                stroke: isIdle ? "#A8A095" : isPaused ? "#998F7E" : theme.color,
                strokeDasharray: isIdle ? "3 3" : isPaused ? "4 2" : "87.96",
                strokeDashoffset: isIdle ? 0 : target > 0 ? strokeOffset : 0,
                opacity: isIdle ? 0.55 : target > 0 ? 1 : 0.6,
              }}
            />
          </svg>
          <div
            className="morph-gauge-icon"
            style={{ color: isIdle ? "#78716C" : isPaused ? "#998F7E" : theme.color }}
          >
            {isIdle ? (
              <img
                src={logoUrl}
                alt="One Day"
                style={{ width: 16, height: 16, borderRadius: 4, display: "block" }}
              />
            ) : (
              <ActiveIcon size={14} />
            )}
          </div>
        </div>

        <div className="morph-session-info">
          <div className="morph-cat-row">
            <span
              className="morph-cat-name"
              style={{ color: isIdle ? "#655D4F" : isPaused ? "#998F7E" : theme.color }}
            >
              {isIdle ? "No session" : currentCategory}
            </span>
            {!isIdle && isPaused && <span className="morph-paused-badge">Paused</span>}
          </div>
          <span className="morph-time-text">
            {isIdle ? (
              "Ready to focus"
            ) : (
              <>
                {formatTime(elapsed)}
                {state.target_minutes > 0 ? ` / ${state.target_minutes}m` : ""}
              </>
            )}
          </span>
        </div>

        <button
          type="button"
          className={`pill-todos-toggle${showTodos ? " active" : ""}`}
          onPointerDown={(e) => e.stopPropagation()}
          onClick={handleToggleTodosView}
          title={showTodos ? "Back to timer controls" : "Daily Todos"}
          aria-label="Toggle Daily Todos"
        >
          <CheckSquareIcon size={12} />
          {pendingTodosCount > 0 && (
            <span className="pill-todos-badge">{pendingTodosCount}</span>
          )}
        </button>
      </div>

      {/* ── Expanded Content (Smoothly reveals on hover) ── */}
      <div className="morph-expanded-body">
        <div className="morph-divider" />

        {showTodos ? (
          <div className="pill-todos-panel">
            <form className="pill-todo-form" onSubmit={handleAddTodoSubmit}>
              <input
                className="pill-todo-input"
                placeholder={todoRecurring ? "Add daily todo..." : "Add for today..."}
                value={todoTitle}
                onChange={(e) => setTodoTitle(e.target.value)}
                onPointerDown={(e) => e.stopPropagation()}
                maxLength={80}
              />
              <button
                type="button"
                className={`pill-todo-repeat${todoRecurring ? " active" : ""}`}
                onClick={(e) => {
                  e.stopPropagation();
                  setTodoRecurring((v) => !v);
                }}
                title={
                  todoRecurring
                    ? "Repeats daily (click for today only)"
                    : "Today only (click to repeat daily)"
                }
              >
                <RefreshIcon size={11} />
              </button>
              <button
                type="submit"
                className="pill-todo-add-btn"
                disabled={!todoTitle.trim()}
                title="Add todo"
              >
                <PlusIcon size={12} />
              </button>
            </form>

            <div className="pill-todo-list">
              {dailyTodos.length === 0 ? (
                <div className="pill-todo-empty">
                  No todos yet. Add a daily habit or task for today.
                </div>
              ) : (
                dailyTodos.map((todo) => (
                  <div
                    key={todo.id}
                    className={`pill-todo-row${todo.is_done_today ? " done" : ""}`}
                  >
                    <button
                      type="button"
                      className={`pill-todo-check${todo.is_done_today ? " checked" : ""}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleDailyTodo?.(todo.id);
                      }}
                      title={todo.is_done_today ? "Mark incomplete" : "Mark done"}
                    >
                      {todo.is_done_today && <CheckIcon size={10} />}
                    </button>
                    <span className="pill-todo-title" title={todo.title}>
                      {todo.title}
                    </span>
                    {todo.is_recurring && (
                      <span className="pill-todo-rec" title="Repeats daily">
                        <RefreshIcon size={9} />
                      </span>
                    )}
                    {!todo.is_done_today && onStartTodoFocus && (
                      <button
                        type="button"
                        className="pill-todo-action"
                        onClick={(e) => {
                          e.stopPropagation();
                          onStartTodoFocus(todo);
                        }}
                        title="Start focus on this todo"
                      >
                        <PlayIcon size={10} />
                      </button>
                    )}
                    <button
                      type="button"
                      className="pill-todo-action danger"
                      onClick={(e) => {
                        e.stopPropagation();
                        onDeleteDailyTodo?.(todo.id);
                      }}
                      title="Delete todo"
                    >
                      <XIcon size={10} />
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>
        ) : (
          <>
            <div className="morph-section-label">
              {isIdle ? "Quick Start (25m)" : "Switch Activity"}
            </div>
            <div className="morph-chip-grid">
              {CATEGORIES.map(({ id, label, icon: Icon }) => {
                const isCurrent = !isIdle && id === currentCategory;
                const catCfg = CATEGORY_CONFIG[id];
                return (
                  <button
                    key={id}
                    type="button"
                    className={`activity-chip ${isCurrent ? "current" : ""}`}
                    style={
                      isCurrent
                        ? {
                            backgroundColor: catCfg.bg,
                            borderColor: catCfg.border,
                            color: catCfg.color,
                          }
                        : {}
                    }
                    onClick={(e) => {
                      e.stopPropagation();
                      onSwitchCategory(id);
                    }}
                  >
                    <Icon size={12} className="chip-icon" />
                    <span>{label}</span>
                  </button>
                );
              })}
            </div>

            <div className="morph-bottom-actions">
              {isIdle ? (
                <>
                  <button
                    type="button"
                    className="quick-action-btn"
                    onClick={(e) => {
                      e.stopPropagation();
                      onStartFocus?.();
                    }}
                    title="Choose activity & duration"
                  >
                    <PlayIcon size={12} />
                    <span>Start</span>
                  </button>
                  <button
                    type="button"
                    className="quick-action-btn"
                    onClick={(e) => {
                      e.stopPropagation();
                      onOpenDashboard?.();
                    }}
                    title="Open Dashboard"
                  >
                    <HomeIcon size={12} />
                    <span>Home</span>
                  </button>
                  <button
                    type="button"
                    className="quick-action-btn danger"
                    onClick={(e) => {
                      e.stopPropagation();
                      setIsHovered(false);
                      invoke("set_pill_region_collapsed").catch(() => {});
                      onHideToTray?.();
                    }}
                    title="Hide island to system tray"
                  >
                    <XIcon size={12} />
                    <span>Hide</span>
                  </button>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    className={`quick-action-btn ${isPaused ? "active-paused" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onTogglePause();
                    }}
                    title={isPaused ? "Resume focus timer" : "Pause focus timer"}
                  >
                    {isPaused ? <PlayIcon size={12} /> : <PauseIcon size={12} />}
                    <span>{isPaused ? "Resume" : "Pause"}</span>
                  </button>
                  <button
                    type="button"
                    className={`quick-action-btn ${addedFeedback ? "active-success" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleAddFiveMinutes();
                    }}
                    title="Add 5 minutes to duration"
                  >
                    <PlusIcon size={12} />
                    <span>{addedFeedback ? "+5m Added" : "+5m"}</span>
                  </button>
                  <button
                    type="button"
                    className="quick-action-btn danger"
                    onClick={(e) => {
                      e.stopPropagation();
                      onEndSession();
                    }}
                    title="Stop session"
                  >
                    <span>End</span>
                  </button>
                </>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
