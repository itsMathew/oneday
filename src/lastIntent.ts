export interface LastIntent {
  category: string;
  label: string;
  minutes: number;
}

const STORAGE_KEY = "oneday:last-intent";

export function readLastIntent(): LastIntent | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<LastIntent>;
    if (
      typeof parsed.category !== "string" ||
      typeof parsed.label !== "string" ||
      typeof parsed.minutes !== "number" ||
      !Number.isFinite(parsed.minutes) ||
      parsed.minutes < 0
    ) {
      return null;
    }
    return {
      category: parsed.category,
      label: parsed.label,
      minutes: parsed.minutes,
    };
  } catch {
    return null;
  }
}

export function saveLastIntent(intent: LastIntent) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(intent));
  } catch {
    // storage can be unavailable; the picker still works without memory
  }
}
