import { ClockIcon, CoffeeIcon, ShieldAlertIcon, XIcon } from "./Icons";

interface Props {
  target: string;
  isWebsite: boolean;
  suggestedTask?: string;
  onCloseTarget: () => void;
  onRemindLater: () => void;
  onChillMode: () => void;
}

export function BlockerCard({
  target,
  isWebsite,
  suggestedTask,
  onCloseTarget,
  onRemindLater,
  onChillMode,
}: Props) {
  return (
    <div className="nudge-card blocker-card">
      <div className="nudge-header">
        <div className="nudge-icon-wrap warning">
          <ShieldAlertIcon size={17} />
        </div>
        <div className="nudge-headings">
          <p className="nudge-text">
            Close <code>{target}</code>?
          </p>
          <p className="nudge-subtext">
            {suggestedTask
              ? `Get back to "${suggestedTask}"`
              : isWebsite
              ? "Close this distracting tab and get things done."
              : "Close this app and get back on track."}
          </p>
        </div>
      </div>

      <div className="nudge-actions">
        <button
          type="button"
          className="nudge-btn primary"
          onClick={onCloseTarget}
        >
          <XIcon size={14} />
          <span>Close {target}</span>
        </button>
        <button
          type="button"
          className="nudge-btn secondary"
          onClick={onChillMode}
        >
          <CoffeeIcon size={14} />
          <span>Chill for 25m</span>
        </button>
        <button
          type="button"
          className="nudge-btn ghost"
          onClick={onRemindLater}
        >
          <ClockIcon size={14} />
          <span>Remind me in 5m</span>
        </button>
      </div>
    </div>
  );
}
