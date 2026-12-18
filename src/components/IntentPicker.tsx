import { useEffect, useState } from "react";
import logoUrl from "../../Logo SVG.svg";
import type { LongTermGoal, UpcomingItem } from "../types";
import {
  HammerIcon,
  BookOpenIcon,
  GamepadIcon,
  CoffeeIcon,
  ArrowRightIcon,
  CalendarIcon,
  CheckSquareIcon,
  ClockIcon,
  HomeIcon,
  ShieldAlertIcon,
} from "./Icons";
import { readLastIntent } from "../lastIntent";

type Category = "Building" | "Learning" | "Gaming" | "Chilling";

function isCategory(value: string): value is Category {
  return (
    value === "Building" ||
    value === "Learning" ||
    value === "Gaming" ||
    value === "Chilling"
  );
}

interface CategoryOption {
  id: Category;
  label: string;
  icon: React.ComponentType<{ size?: number; className?: string }>;
}

const CATEGORIES: CategoryOption[] = [
  { id: "Building", label: "Building", icon: HammerIcon },
  { id: "Learning", label: "Learning", icon: BookOpenIcon },
  { id: "Gaming",   label: "Gaming",   icon: GamepadIcon },
  { id: "Chilling", label: "Chilling", icon: CoffeeIcon },
];

const TIME_PRESETS = [
  { label: "25m", value: 25 },
  { label: "45m", value: 45 },
  { label: "90m", value: 90 },
  { label: "Open", value: 0 },
];

interface Props {
  upcomingItems: UpcomingItem[];
  goals: LongTermGoal[];
  prefill?: { category: string; label: string } | null;
  onStart: (category: string, label: string, targetMinutes: number) => void;
  onOpenDashboard: () => void;
}

export function IntentPicker({
  upcomingItems,
  goals,
  prefill,
  onStart,
  onOpenDashboard,
}: Props) {
  const [lastIntent] = useState(readLastIntent);
  const [category, setCategory] = useState<Category | null>(
    prefill && isCategory(prefill.category)
      ? prefill.category
      : lastIntent && isCategory(lastIntent.category)
      ? lastIntent.category
      : null
  );
  const [label, setLabel] = useState(prefill?.label ?? "");
  const [targetMinutes, setTargetMinutes] = useState<number>(
    lastIntent?.minutes ?? 25
  );
  const [deterredByGoal, setDeterredByGoal] = useState<LongTermGoal | null>(null);
  const [bypassedGoalIds, setBypassedGoalIds] = useState<number[]>([]);

  useEffect(() => {
    if (prefill) {
      if (
        prefill.category === "Building" ||
        prefill.category === "Learning" ||
        prefill.category === "Gaming" ||
        prefill.category === "Chilling"
      ) {
        setCategory(prefill.category);
      }
      setLabel(prefill.label);
    }
  }, [prefill]);

  const handleSelectCategory = (cat: Category) => {
    const matchingGoal = goals.find(
      (g) =>
        g.is_active &&
        !bypassedGoalIds.includes(g.id) &&
        g.deter_categories.some((d) => d.toLowerCase() === cat.toLowerCase())
    );

    setCategory(cat);
    if (matchingGoal) {
      setDeterredByGoal(matchingGoal);
    } else {
      setDeterredByGoal(null);
    }
  };

  const handlePickUpcoming = (item: UpcomingItem) => {
    setLabel(item.title);
    const cat =
      item.suggested_category === "Learning" ? "Learning" : "Building";
    setCategory(cat);
    setDeterredByGoal(null);
  };

  const handleAcceptGoalRedirect = () => {
    if (!deterredByGoal) return;
    onStart(
      deterredByGoal.target_category,
      deterredByGoal.title,
      deterredByGoal.default_minutes
    );
  };

  const handleBypassDeterrence = () => {
    if (deterredByGoal) {
      setBypassedGoalIds((prev) => [...prev, deterredByGoal.id]);
    }
    setDeterredByGoal(null);
  };

  const canStart = category !== null && !deterredByGoal;

  const durationPresets =
    lastIntent &&
    lastIntent.minutes > 0 &&
    ![25, 45, 90].includes(lastIntent.minutes)
      ? [
          { label: `${lastIntent.minutes}m`, value: lastIntent.minutes },
          ...TIME_PRESETS,
        ]
      : TIME_PRESETS;

  const canRepeatLast =
    Boolean(lastIntent?.label.trim()) &&
    Boolean(lastIntent && isCategory(lastIntent.category)) &&
    !prefill &&
    !deterredByGoal;

  return (
    <div className="intent-picker">
      <div className="picker-header">
        <div className="picker-badge dash-brand-badge">
          <img src={logoUrl} alt="OneDay" className="dash-brand-logo" />
        </div>
        <div className="picker-headings">
          <h1 className="picker-title">OneDay</h1>
          <p className="picker-subtitle">Choose activity and target duration</p>
        </div>
        <button
          type="button"
          className="picker-dash-btn"
          title="Open Dashboard"
          onClick={onOpenDashboard}
        >
          <HomeIcon size={14} />
        </button>
      </div>

      {canRepeatLast && lastIntent && isCategory(lastIntent.category) && (
        <button
          type="button"
          className="picker-repeat-btn"
          onClick={() =>
            onStart(lastIntent.category, lastIntent.label, lastIntent.minutes)
          }
          title="Start the same session again"
        >
          <ClockIcon size={12} />
          <span className="picker-repeat-label">
            Repeat “{lastIntent.label}”
          </span>
          <span className="picker-repeat-dur">
            {lastIntent.minutes > 0 ? `${lastIntent.minutes}m` : "Open"}
          </span>
          <ArrowRightIcon size={12} />
        </button>
      )}

      {/* ── Pending Google Tasks & Calendar Events ── */}
      {upcomingItems.length > 0 && !deterredByGoal && (
        <div className="picker-upcoming">
          <div className="picker-section-label">Pending &amp; Upcoming</div>
          <div className="picker-upcoming-list">
            {upcomingItems.slice(0, 4).map((item) => {
              const isPicked = label === item.title;
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`picker-upcoming-chip${isPicked ? " selected" : ""}`}
                  onClick={() => handlePickUpcoming(item)}
                  title={`${item.title} (${item.when_label})`}
                >
                  {item.source === "task" ? (
                    <CheckSquareIcon size={12} />
                  ) : (
                    <CalendarIcon size={12} />
                  )}
                  <span className="chip-title">{item.title}</span>
                  <span className="chip-when">{item.when_label}</span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* ── Long-Term Goal Deterrence Prompt ── */}
      {deterredByGoal ? (
        <div className="deterrence-banner">
          <div className="deterrence-header">
            <ShieldAlertIcon size={18} className="deterrence-icon" />
            <div>
              <div className="deterrence-title">
                Remember your goal: {deterredByGoal.title}
              </div>
              <div className="deterrence-sub">
                {deterredByGoal.description ||
                  `You set a goal to work on ${deterredByGoal.title} whenever possible instead of ${category}.`}
              </div>
            </div>
          </div>
          <div className="deterrence-actions">
            <button
              type="button"
              className="start-btn"
              onClick={handleAcceptGoalRedirect}
            >
              <span>
                Do {deterredByGoal.title} ({deterredByGoal.default_minutes}m)
              </span>
              <ArrowRightIcon size={14} />
            </button>
            <button
              type="button"
              className="deterrence-bypass-btn"
              onClick={handleBypassDeterrence}
            >
              Continue with {category} anyway
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className="picker-section-label">Category</div>
          <div className="category-grid">
            {CATEGORIES.map(({ id, label: catLabel, icon: Icon }) => {
              const isSelected = category === id;
              return (
                <button
                  key={id}
                  type="button"
                  className={`category-pill cat-${id.toLowerCase()}${isSelected ? " selected" : ""}`}
                  onClick={() => handleSelectCategory(id)}
                >
                  <Icon size={15} className="category-icon" />
                  <span>{catLabel}</span>
                </button>
              );
            })}
          </div>

          <div className="picker-section-label">Task (Optional)</div>
          <input
            className="label-input"
            placeholder="e.g. Implement auth flow or review PRs"
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && canStart) {
                e.preventDefault();
                onStart(category!, label, targetMinutes);
              }
            }}
            maxLength={60}
          />

          <div className="picker-section-label">Duration</div>
          <div className="time-presets">
            {durationPresets.map((p) => (
              <button
                key={p.label}
                type="button"
                className={`time-pill${targetMinutes === p.value ? " selected" : ""}`}
                onClick={() => setTargetMinutes(p.value)}
              >
                {p.label}
              </button>
            ))}
          </div>

          <button
            type="button"
            className="start-btn"
            disabled={!canStart}
            onClick={() => canStart && onStart(category!, label, targetMinutes)}
          >
            <span>Begin Session</span>
            <ArrowRightIcon size={15} />
          </button>
        </>
      )}
    </div>
  );
}
