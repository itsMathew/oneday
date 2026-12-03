import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import logoUrl from "../../Logo SVG.svg";

const PRIVACY_URL = "https://YOUR_SITE_DOMAIN/privacy";
const TERMS_URL = "https://YOUR_SITE_DOMAIN/terms";
import type {
  LongTermGoal,
  SessionSummary,
  TodayUsageReport,
  UpcomingItem,
} from "../types";
import { ArrowRightIcon, FocusIcon, GlobeIcon, XIcon } from "./Icons";

export const DEMO_TODAY_USAGE: TodayUsageReport = {
  date: "demo",
  device_id: "demo",
  total_tracked_secs: 8820,
  productive_secs: 4920,
  non_productive_secs: 3900,
  apps: [
    {
      exe_name: "code.exe",
      display_name: "Visual Studio Code",
      total_secs: 3480,
      productive_secs: 3480,
      leisure_secs: 0,
      distracted_secs: 0,
      top_category: "Building",
      is_productive_override: true,
    },
    {
      exe_name: "youtube.com",
      display_name: "youtube.com",
      total_secs: 1920,
      productive_secs: 0,
      leisure_secs: 1920,
      distracted_secs: 0,
      top_category: "Unassigned",
      is_productive_override: null,
    },
    {
      exe_name: "github.com",
      display_name: "github.com",
      total_secs: 1440,
      productive_secs: 1440,
      leisure_secs: 0,
      distracted_secs: 0,
      top_category: "Building",
      is_productive_override: true,
    },
    {
      exe_name: "instagram.com",
      display_name: "instagram.com",
      total_secs: 1080,
      productive_secs: 0,
      leisure_secs: 0,
      distracted_secs: 1080,
      top_category: "Distracted",
      is_productive_override: null,
    },
    {
      exe_name: "steam.exe",
      display_name: "Steam",
      total_secs: 900,
      productive_secs: 0,
      leisure_secs: 900,
      distracted_secs: 0,
      top_category: "Gaming",
      is_productive_override: null,
    },
  ],
};

export const DEMO_UPCOMING_ITEMS: UpcomingItem[] = [
  {
    id: "demo-1",
    source: "local",
    title: "Finish API rate-limiter",
    when_label: "Local task",
    notes: "",
    suggested_category: "Building",
  },
  {
    id: "demo-2",
    source: "task",
    title: "Review PR #42 — Auth flow",
    when_label: "Today, 4:00 PM",
    notes: "",
    suggested_category: "Building",
  },
  {
    id: "demo-3",
    source: "calendar",
    title: "System Design Study",
    when_label: "Tomorrow, 11:00 AM",
    notes: "",
    suggested_category: "Learning",
  },
];

export const DEMO_RECENT_SESSIONS: SessionSummary[] = [
  {
    id: 1,
    category: "Building",
    label: "OneDay setup",
    target_secs: 2700,
    actual_secs: 2700,
    started_at: "",
    ended_at: "",
  },
  {
    id: 2,
    category: "Learning",
    label: "Rust async streams",
    target_secs: 1800,
    actual_secs: 1800,
    started_at: "",
    ended_at: "",
  },
];

export const DEMO_GOALS: LongTermGoal[] = [
  {
    id: 1,
    title: "LeetCode Practice",
    description: "Solve 1 problem whenever tempted to game",
    target_category: "Building",
    deter_categories: ["Gaming", "Chilling"],
    default_minutes: 25,
    is_active: true,
    created_at: "",
  },
];

interface TourStep {
  id: string;
  targetSelector: string | null;
  tab: "overview" | "sessions" | "goals";
  title: string;
  body: string;
  tip?: string;
}

const TOUR_STEPS: TourStep[] = [
  {
    id: "screentime",
    targetSelector: '[data-tour="usage-card"]',
    tab: "overview",
    title: "Screen Time",
    body: "Every app and website you use is tracked locally. Hover any row to mark it Productive, flag it to prompt when opened, or hide it.",
    tip: "The insight box surfaces fragmentation or alerts you when a flagged distraction crosses 15 minutes.",
  },
  {
    id: "tasks",
    targetSelector: '[data-tour="tasks-card"]',
    tab: "overview",
    title: "Tasks & Quick Start",
    body: "Add tasks right here, connect Google Tasks & Calendar, or use the Quick Start bar to launch a session in one click.",
  },
  {
    id: "sessions",
    targetSelector: '[data-tour="sessions-page"]',
    tab: "sessions",
    title: "History & Past Screen Time",
    body: "Browse any past day's Screen Time breakdown alongside your completed focus sessions and 7-day trend.",
  },
  {
    id: "goals",
    targetSelector: '[data-tour="goals-page"]',
    tab: "goals",
    title: "Long-Term Goals & Smart Blocker",
    body: "Set goals like LeetCode Practice to deter Gaming or Chilling in the Intent Picker. OneDay also watches for distracting apps & sites (like instagram.com or steam.exe) and prompts you to close them or snooze for 5m.",
  },
  {
    id: "extension",
    targetSelector: null,
    tab: "overview",
    title: "Track Websites with the Browser Extension",
    body: "To see specific websites (like youtube.com or github.com) instead of just your browser, and to close distracting tabs in one click, install the OneDay browser extension.",
  },
  {
    id: "start-focus",
    targetSelector: '[data-tour="start-focus-btn"]',
    tab: "overview",
    title: "Start Your First Focus Session",
    body: "Whenever you're ready, click Start Focus to pick an activity, choose a duration, and dock OneDay into its minimal floating timer pill.",
  },
];

interface Props {
  hasWebsitesTracked: boolean;
  telemetryEnabled: boolean;
  onToggleTelemetry: (enabled: boolean) => void;
  onStepTabChange: (tab: "overview" | "sessions" | "goals") => void;
  onFinish: () => void;
}

export function OnboardingTour({
  hasWebsitesTracked,
  telemetryEnabled,
  onToggleTelemetry,
  onStepTabChange,
  onFinish,
}: Props) {
  const [started, setStarted] = useState(false);
  const [agreedToPolicies, setAgreedToPolicies] = useState(false);
  const [stepIdx, setStepIdx] = useState(0);
  const [spotRect, setSpotRect] = useState<DOMRect | null>(null);

  const openExternal = (e: React.MouseEvent, url: string) => {
    e.preventDefault();
    e.stopPropagation();
    void invoke("open_external_url", { url });
  };

  const step = TOUR_STEPS[stepIdx];

  useEffect(() => {
    if (!started) return;
    onStepTabChange(step.tab);
    const timer = window.setTimeout(() => {
      if (!step.targetSelector) {
        setSpotRect(null);
        return;
      }
      const el = document.querySelector(step.targetSelector);
      if (el) {
        setSpotRect(el.getBoundingClientRect());
      } else {
        setSpotRect(null);
      }
    }, 60);
    return () => clearTimeout(timer);
  }, [started, stepIdx, step.tab, step.targetSelector, onStepTabChange]);

  const isLast = stepIdx === TOUR_STEPS.length - 1;

  if (!started) {
    return (
      <div className="onboarding-backdrop onboarding-welcome-backdrop">
        <div className="onboarding-welcome-card">
          <img src={logoUrl} alt="One Day" className="onboarding-welcome-logo" />
          <h2 className="onboarding-welcome-title">One Day</h2>
          <p className="onboarding-welcome-sub">
            Intentional focus &amp; local-only screen time.
          </p>
          <div className="onboarding-consents">
            <label className="onboarding-consent-item">
              <input
                type="checkbox"
                checked={agreedToPolicies}
                onChange={(e) => setAgreedToPolicies(e.target.checked)}
              />
              <span>
                I agree to the{" "}
                <a
                  href={PRIVACY_URL}
                  className="onboarding-consent-link"
                  onClick={(e) => openExternal(e, PRIVACY_URL)}
                >
                  Privacy Policy
                </a>{" "}
                and{" "}
                <a
                  href={TERMS_URL}
                  className="onboarding-consent-link"
                  onClick={(e) => openExternal(e, TERMS_URL)}
                >
                  Terms of Service
                </a>
                <span className="onboarding-consent-req"> *</span>
              </span>
            </label>
            <label className="onboarding-consent-item">
              <input
                type="checkbox"
                checked={telemetryEnabled}
                onChange={(e) => onToggleTelemetry(e.target.checked)}
              />
              <span>
                Send anonymous usage telemetry
                <span className="onboarding-consent-hint">
                  App version &amp; basic feature events only—never window titles or URLs
                </span>
              </span>
            </label>
          </div>
          <button
            type="button"
            className="dash-primary-btn onboarding-start-btn"
            disabled={!agreedToPolicies}
            onClick={() => setStarted(true)}
          >
            <span>Get Started</span>
            <ArrowRightIcon size={14} />
          </button>
          <button
            type="button"
            className="onboarding-skip-btn"
            disabled={!agreedToPolicies}
            onClick={onFinish}
          >
            Skip tour
          </button>
        </div>
      </div>
    );
  }

  // Position tooltip card cleanly so it never overlaps the highlighted box or clips off screen
  const cardStyle: React.CSSProperties = (() => {
    if (!spotRect) {
      return {
        top: "50%",
        left: "50%",
        transform: "translate(-50%, -50%)",
      };
    }
    const winW = window.innerWidth;
    const winH = window.innerHeight;
    const cardW = 340;

    // Prefer placing to the right of left-column targets, or left of right-column targets
    if (spotRect.left < winW / 2 && spotRect.right + cardW + 24 < winW) {
      return {
        top: Math.max(64, Math.min(winH - 250, spotRect.top + 16)),
        left: spotRect.right + 16,
      };
    }
    if (spotRect.left - cardW - 24 > 16) {
      return {
        top: Math.max(64, Math.min(winH - 250, spotRect.top + 16)),
        left: spotRect.left - cardW - 16,
      };
    }
    return {
      bottom: 24,
      left: "50%",
      transform: "translateX(-50%)",
    };
  })();

  return (
    <div className={`onboarding-backdrop${spotRect ? " has-spotlight" : ""}`}>
      {spotRect && (
        <div
          className="onboarding-spotlight"
          style={{
            top: spotRect.top - 4,
            left: spotRect.left - 4,
            width: spotRect.width + 8,
            height: spotRect.height + 8,
          }}
        />
      )}

      <div className="onboarding-card" style={cardStyle}>
        <div className="onboarding-card-top">
          <div className="onboarding-step-pill">
            <FocusIcon size={13} />
            <span>
              Step {stepIdx + 1} of {TOUR_STEPS.length}
            </span>
          </div>
          <button
            type="button"
            className="win-btn"
            title="Skip tour"
            onClick={onFinish}
          >
            <XIcon size={13} />
          </button>
        </div>

        <h3 className="onboarding-title">{step.title}</h3>
        <p className="onboarding-body">{step.body}</p>

        {step.tip && <div className="onboarding-tip">{step.tip}</div>}

        {step.id === "extension" && (
          <div className="onboarding-ext-box">
            {hasWebsitesTracked ? (
              <div className="ext-status ok">
                <GlobeIcon size={14} />
                <span>Website tracking is already active!</span>
              </div>
            ) : (
              <>
                <div className="ext-status">
                  <GlobeIcon size={14} />
                  <span>Extension not detected yet — load the <code>extension/</code> folder:</span>
                </div>
                <ul className="ext-steps">
                  <li>
                    <strong>Chrome / Brave / Edge:</strong>{" "}
                    <code>chrome://extensions</code> → Developer mode →{" "}
                    <strong>Load unpacked</strong>
                  </li>
                  <li>
                    <strong>Firefox / Zen:</strong>{" "}
                    <code>about:debugging</code> → This Firefox →{" "}
                    <strong>Load Temporary Add-on</strong> (<code>manifest.json</code>)
                  </li>
                </ul>
              </>
            )}
          </div>
        )}

        <div className="onboarding-footer">
          <div className="onboarding-dots">
            {TOUR_STEPS.map((s, i) => (
              <span
                key={s.id}
                className={`onboarding-dot${i === stepIdx ? " active" : ""}`}
              />
            ))}
          </div>

          <div className="onboarding-actions">
            {stepIdx > 0 && (
              <button
                type="button"
                className="dash-secondary-btn small"
                onClick={() => setStepIdx((i) => i - 1)}
              >
                Back
              </button>
            )}
            <button
              type="button"
              className="dash-primary-btn"
              onClick={() => {
                if (isLast) {
                  onFinish();
                } else {
                  setStepIdx((i) => i + 1);
                }
              }}
            >
              <span>{isLast ? "Get Started" : "Next"}</span>
              <ArrowRightIcon size={13} />
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
