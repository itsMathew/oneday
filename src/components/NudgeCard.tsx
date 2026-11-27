import {
  AlertTriangleIcon,
  MoonIcon,
  CheckIcon,
  CoffeeIcon,
  ClockIcon,
  XIcon,
} from "./Icons";

interface Props {
  reason:          "distraction" | "afk" | "time-up" | null;
  offendingApp:    string;
  category:        string;
  timeUpMinutes?:  number;
  onBackToWork:    () => void;
  onSwitchChilling: () => void;
  onSnooze:        () => void;
  onExtendTenMinutes?: () => void;
  onClose:         () => void;
}

export function NudgeCard({
  reason,
  offendingApp,
  category,
  timeUpMinutes,
  onBackToWork,
  onSwitchChilling,
  onSnooze,
  onExtendTenMinutes,
  onClose,
}: Props) {
  const isDistraction = reason === "distraction";
  const isTimeUp = reason === "time-up";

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
          ) : isTimeUp ? (
            <ClockIcon size={16} />
          ) : (
            <MoonIcon size={16} />
          )}
        </div>

        <div className="nudge-header-text">
          <p className="nudge-title">
            {isDistraction
              ? `Still ${category || "focused"}?`
              : isTimeUp
              ? `${category || "Break"} time's up`
              : "Welcome back"}
          </p>
          <p className="nudge-subtext">
            {isDistraction && offendingApp ? (
              <>Switched to <code>{offendingApp}</code></>
            ) : isTimeUp ? (
              <>{timeUpMinutes ? `${timeUpMinutes}m` : "Your set time"} is done. Ready to wrap up?</>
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
        {isTimeUp ? (
          <>
            <button type="button" className="nudge-btn primary" onClick={onBackToWork}>
              <CheckIcon size={14} className="btn-icon" />
              <span>End &amp; get back</span>
            </button>
            {onExtendTenMinutes && (
              <button type="button" className="nudge-btn secondary" onClick={onExtendTenMinutes}>
                <ClockIcon size={14} className="btn-icon" />
                <span>+10m more</span>
              </button>
            )}
            <button type="button" className="nudge-btn ghost" onClick={onClose}>
              <span>Dismiss</span>
            </button>
          </>
        ) : (
          <>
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
          </>
        )}
      </div>
    </div>
  );
}
