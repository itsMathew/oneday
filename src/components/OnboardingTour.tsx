import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import logoUrl from "../../Logo SVG.svg";

const PRIVACY_URL = "https://YOUR_SITE_DOMAIN/privacy";
const TERMS_URL = "https://YOUR_SITE_DOMAIN/terms";
import { ArrowRightIcon, FocusIcon, GlobeIcon, XIcon } from "./Icons";

interface TourStep {
  id: string;
  targetSelector: string | null;
  tab: "overview" | "sessions" | "goals";
  title: string;
  body: string;
  tip?: string;
}

const BASE_TOUR_STEPS: TourStep[] = [
  {
    id: "start-focus",
    targetSelector: '[data-tour="start-focus-btn"]',
    tab: "overview",
    title: "One thing at a time",
    body: "Pick an activity and a duration, then OneDay docks into a small floating pill. Click the pill any time to pause, add time, or end.",
    tip: "Start with 25 minutes. You can always add ten more when the chime goes off.",
  },
  {
    id: "tasks",
    targetSelector: '[data-tour="tasks-card"]',
    tab: "overview",
    title: "Tasks without the tab hopping",
    body: "Add a task here or connect Google Tasks & Calendar. Press Start on any item to jump straight into a session with the right activity.",
  },
  {
    id: "screentime",
    targetSelector: '[data-tour="usage-card"]',
    tab: "overview",
    title: "Your day stays on your device",
    body: "Every app is tracked locally. Hover a row to mark it productive, add it to the distracting list, or hide it from your report.",
  },
  {
    id: "goals",
    targetSelector: '[data-tour="goals-page"]',
    tab: "goals",
    title: "Goals that gently push back",
    body: "Attach a long-term goal to Gaming or Chilling and the picker will offer your goal instead. The blocker only uses the list you control, and only while a focus session is running.",
  },
];

const EXTENSION_STEP: TourStep = {
  id: "extension",
  targetSelector: null,
  tab: "overview",
  title: "See websites, not just browsers",
  body: "The optional browser extension adds per-site minutes and lets OneDay close distracting tabs for you. Without it, desktop apps are still tracked.",
};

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

  // Only ask people to install the extension when it is actually missing.
  const tourSteps = useMemo(() => {
    if (hasWebsitesTracked) return BASE_TOUR_STEPS;
    const steps = [...BASE_TOUR_STEPS];
    steps.splice(3, 0, EXTENSION_STEP);
    return steps;
  }, [hasWebsitesTracked]);

  const openExternal = (e: React.MouseEvent, url: string) => {
    e.preventDefault();
    e.stopPropagation();
    void invoke("open_external_url", { url });
  };

  const currentIdx = Math.min(stepIdx, tourSteps.length - 1);
  const step = tourSteps[currentIdx];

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

  const isLast = currentIdx === tourSteps.length - 1;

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
                Send anonymous usage telemetry{" "}
                <span className="onboarding-consent-optional">(optional)</span>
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
              Step {currentIdx + 1} of {tourSteps.length}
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
          </div>
        )}

        <div className="onboarding-footer">
          <div className="onboarding-dots">
            {tourSteps.map((s, i) => (
              <span
                key={s.id}
                className={`onboarding-dot${i === currentIdx ? " active" : ""}`}
              />
            ))}
          </div>

          <div className="onboarding-actions">
            {currentIdx > 0 && (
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
