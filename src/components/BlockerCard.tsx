import { ClockIcon, CoffeeIcon, ShieldAlertIcon, XIcon } from "./Icons";

interface Props {
  target: string;
  isWebsite: boolean;
  suggestedTask?: string;
  onCloseTarget: () => void;
  onSnooze: (minutes: number) => void;
  onAllowForSession: () => void;
  onNeverNudge: () => void;
  onChillMode: () => void;
}

export function BlockerCard({
  target,
  isWebsite,
  suggestedTask,
  onCloseTarget,
  onSnooze,
  onAllowForSession,
  onNeverNudge,
  onChillMode,
}: Props) {
  return (
    <div className="nudge-card blocker-card">
      <div className="nudge-header">
        <div className="nudge-icon-badge warning">
          <ShieldAlertIcon size={16} />
        </div>
        <div className="nudge-header-text">
          <p className="nudge-title">
            Close <code>{target}</code>?
          </p>
          <p className="nudge-subtext">
            {suggestedTask
              ? `Back to "${suggestedTask}"`
              : isWebsite
              ? "This site is on your distracting list."
              : "This app is on your distracting list."}
          </p>
        </div>
      </div>

      <div className="nudge-actions">
        <button
          type="button"
          className="nudge-btn primary"
          onClick={onCloseTarget}
        >
          <XIcon size={14} className="btn-icon" />
          <span>Close {target}</span>
        </button>

        <div className="nudge-inline-row">
          <button
            type="button"
            className="nudge-btn secondary"
            onClick={onAllowForSession}
            title="Keep using it until this focus session ends"
          >
            <ShieldAlertIcon size={13} className="btn-icon" />
            <span>Allow session</span>
          </button>
          <button
            type="button"
            className="nudge-btn ghost"
            onClick={onChillMode}
            title="Switch to a 25m Chilling session"
          >
            <CoffeeIcon size={13} className="btn-icon" />
            <span>Chill 25m</span>
          </button>
        </div>

        <div className="nudge-snooze-row">
          <span className="nudge-snooze-label">
            <ClockIcon size={11} />
            Remind in
          </span>
          <button type="button" className="nudge-chip" onClick={() => onSnooze(5)}>
            5m
          </button>
          <button type="button" className="nudge-chip" onClick={() => onSnooze(15)}>
            15m
          </button>
          <button type="button" className="nudge-chip" onClick={() => onSnooze(30)}>
            30m
          </button>
        </div>

        <div className="nudge-link-row">
          <button
            type="button"
            className="nudge-link-btn"
            onClick={onNeverNudge}
            title={`Remove ${target} from your distracting list`}
          >
            <ShieldAlertIcon size={11} />
            <span>Never block this</span>
          </button>
        </div>
      </div>
    </div>
  );
}
