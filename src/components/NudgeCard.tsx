import {
  CheckIcon,
  ClockIcon,
  CoffeeIcon,
  MoonIcon,
  ShieldAlertIcon,
  XIcon,
} from "./Icons";

interface Props {
  reason: "distraction" | "afk" | "time-up" | null;
  offendingApp: string;
  category: string;
  timeUpMinutes?: number;
  /** Resume after a distraction / AFK nudge. */
  onBackToWork: () => void;
  /** Time-up default: extend the session instead of ending it. */
  onKeepGoing: () => void;
  /** Secondary time-up action. */
  onEndSession: () => void;
  onSwitchChilling: () => void;
  onSnooze: (minutes: number) => void;
  onAllowForSession: () => void;
  onClose: () => void;
}

export function NudgeCard({
  reason,
  offendingApp,
  category,
  timeUpMinutes,
  onBackToWork,
  onKeepGoing,
  onEndSession,
  onSwitchChilling,
  onSnooze,
  onAllowForSession,
  onClose,
}: Props) {
  const isDistraction = reason === "distraction";
  const isTimeUp = reason === "time-up";

  return (
    <div className="nudge-card">
      <div className="nudge-header">
        <div
          className={`nudge-icon-badge ${
            isDistraction ? "warning" : isTimeUp ? "normal" : "afk"
          }`}
        >
          {isDistraction ? (
            <ShieldAlertIcon size={16} />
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
              ? "Time's up"
              : "Welcome back"}
          </p>
          <p className="nudge-subtext">
            {isDistraction && offendingApp ? (
              <>
                Switched to <code>{offendingApp}</code>
              </>
            ) : isTimeUp ? (
              <>
                {timeUpMinutes ? `${timeUpMinutes}m` : "Your set time"} done. Keep
                going or wrap up?
              </>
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
            <button type="button" className="nudge-btn primary" onClick={onKeepGoing}>
              <CheckIcon size={14} className="btn-icon" />
              <span>Keep going · +10m</span>
            </button>
            <div className="nudge-inline-row">
              <button type="button" className="nudge-btn secondary" onClick={onEndSession}>
                <span>End session</span>
              </button>
              <button type="button" className="nudge-btn ghost" onClick={onClose}>
                <span>Dismiss</span>
              </button>
            </div>
          </>
        ) : (
          <>
            <button type="button" className="nudge-btn primary" onClick={onBackToWork}>
              <CheckIcon size={14} className="btn-icon" />
              <span>Back to focus</span>
            </button>

            {isDistraction && (
              <div className="nudge-snooze-row">
                <span className="nudge-snooze-label">Quiet for</span>
                <button type="button" className="nudge-chip" onClick={() => onSnooze(15)}>
                  15m
                </button>
                <button type="button" className="nudge-chip" onClick={() => onSnooze(30)}>
                  30m
                </button>
                <button type="button" className="nudge-chip" onClick={onAllowForSession}>
                  Session
                </button>
              </div>
            )}

            <div className="nudge-link-row">
              {category !== "Chilling" && (
                <button type="button" className="nudge-link-btn" onClick={onSwitchChilling}>
                  <CoffeeIcon size={11} />
                  <span>Switch to chilling</span>
                </button>
              )}

            </div>
          </>
        )}
      </div>
    </div>
  );
}
