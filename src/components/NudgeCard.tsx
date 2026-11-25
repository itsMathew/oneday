import {
  AlertTriangleIcon,
  MoonIcon,
  CheckIcon,
  CoffeeIcon,
  ClockIcon,
  XIcon,
} from "./Icons";

interface Props {
  reason:          "distraction" | "afk" | null;
  offendingApp:    string;
  category:        string;
  onBackToWork:    () => void;
  onSwitchChilling: () => void;
  onSnooze:        () => void;
  onClose:         () => void;
}

export function NudgeCard({
  reason,
  offendingApp,
  category,
  onBackToWork,
  onSwitchChilling,
  onSnooze,
  onClose,
}: Props) {
  const isDistraction = reason === "distraction";

  return (
    <div className="nudge-card">
      <div className="nudge-header">
        <div
          className={`nudge-icon-badge ${
            isDistraction ? "warning" : "afk"
          }`}
        >
          {isDistraction ? (
            <AlertTriangleIcon size={16} />
          ) : (
            <MoonIcon size={16} />
          )}
        </div>

        <div className="nudge-header-text">
          <p className="nudge-title">
            {isDistraction
              ? `Still ${category || "focused"}?`
              : "Welcome back"}
          </p>
          <p className="nudge-subtext">
            {isDistraction && offendingApp ? (
              <>Switched to <code>{offendingApp}</code></>
            ) : (
              <>Ready to continue {category || "working"}?</>
            )}
          </p>
        </div>

        <button
          type="button"
          className="nudge-close-btn"
          onClick={onClose}
          title="Dismiss"
          aria-label="Dismiss"
        >
          <XIcon size={13} />
        </button>
      </div>

      <div className="nudge-actions">
        <button type="button" className="nudge-btn primary" onClick={onBackToWork}>
          <CheckIcon size={14} className="btn-icon" />
          <span>Resume focus</span>
        </button>
        {category !== "Chilling" && (
          <button type="button" className="nudge-btn secondary" onClick={onSwitchChilling}>
            <CoffeeIcon size={14} className="btn-icon" />
            <span>Switch to Chilling</span>
          </button>
        )}
        {isDistraction && (
          <button type="button" className="nudge-btn ghost" onClick={onSnooze}>
            <ClockIcon size={14} className="btn-icon" />
            <span>Snooze alerts for 5m</span>
          </button>
        )}
      </div>
    </div>
  );
}
