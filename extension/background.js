const api = typeof browser !== "undefined" ? browser : chrome;
const LIVE_ENDPOINT = "http://127.0.0.1:47321/api/browser-activity";
const BATCH_ENDPOINT = "http://127.0.0.1:47321/api/browser-activity/batch";

let lastDomain = "";
let lastTitle = "";
let lastTickAt = Date.now();
let lastSentKey = "";
let lastSentAt = 0;

function extractDomain(rawUrl) {
  if (!rawUrl) return "";
  try {
    const u = new URL(rawUrl);
    if (u.protocol !== "http:" && u.protocol !== "https:") {
      return "";
    }
    return u.hostname.toLowerCase().replace(/^www\./, "");
  } catch {
    return "";
  }
}

function localDateKey() {
  const d = new Date();
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

async function isPaused() {
  try {
    const res = await api.storage.local.get("paused");
    return Boolean(res && res.paused);
  } catch {
    return false;
  }
}

async function closeTabsForDomain(targetDomain) {
  const clean = String(targetDomain || "").toLowerCase().replace(/^www\./, "");
  if (!clean) return;
  try {
    const tabs = await api.tabs.query({});
    const toClose = tabs
      .filter((t) => {
        const dom = extractDomain(t.url);
        if (!dom) return false;
        if (dom === clean) return true;
        if (clean === "youtube.com" && dom === "music.youtube.com") return false;
        return dom.endsWith("." + clean);
      })
      .map((t) => t.id)
      .filter((id) => typeof id === "number");
    if (toClose.length > 0) {
      await api.tabs.remove(toClose);
      lastDomain = "";
    }
  } catch {
    // ignore
  }
}

async function bufferOfflineSeconds(domain, seconds) {
  if (!domain || seconds <= 0) return;
  const date = localDateKey();
  const stored = await api.storage.local.get("offlineQueue");
  const queue = Array.isArray(stored?.offlineQueue) ? stored.offlineQueue : [];

  const existing = queue.find((item) => item.date === date && item.domain === domain);
  if (existing) {
    existing.seconds += seconds;
  } else {
    queue.push({ date, domain, seconds });
  }

  await api.storage.local.set({ offlineQueue: queue });
}

async function flushOfflineQueue() {
  const stored = await api.storage.local.get("offlineQueue");
  const queue = Array.isArray(stored?.offlineQueue) ? stored.offlineQueue : [];
  if (queue.length === 0) return;

  const res = await fetch(BATCH_ENDPOINT, {
    method: "POST",
    headers: { "Content-Type": "text/plain;charset=UTF-8" },
    body: JSON.stringify({ items: queue }),
  });

  if (res.ok) {
    await api.storage.local.set({ offlineQueue: [] });
  }
}

async function sendInactive() {
  lastDomain = "";
  lastTitle = "";
  lastTickAt = Date.now();
  lastSentKey = "inactive";
  lastSentAt = Date.now();

  try {
    await fetch(LIVE_ENDPOINT, {
      method: "POST",
      headers: { "Content-Type": "text/plain;charset=UTF-8" },
      body: JSON.stringify({
        domain: "",
        title: "",
        favicon_url: "",
        browser: typeof browser !== "undefined" ? "firefox" : "chrome",
        is_active: false,
      }),
    });
  } catch {
    // ignore when app offline
  }
}

async function sendCurrentTab(force = false) {
  const now = Date.now();
  const deltaSecs = Math.min(120, Math.max(0, Math.round((now - lastTickAt) / 1000)));
  lastTickAt = now;

  if (await isPaused()) {
    lastDomain = "";
    return;
  }

  let domain = "";
  let title = "";
  let faviconUrl = "";

  try {
    // Strictly check that a browser window is actually in focus (not just lastFocusedWindow)
    const win = await api.windows.getLastFocused({ populate: false });
    if (!win || !win.focused) {
      if (lastDomain) {
        await sendInactive();
      }
      return;
    }

    const tabs = await api.tabs.query({ active: true, windowId: win.id });
    const tab = tabs && tabs[0];
    if (!tab) return;

    domain = extractDomain(tab.url);
    title = tab.title || "";
    if (
      tab.favIconUrl &&
      (tab.favIconUrl.startsWith("http://") ||
        tab.favIconUrl.startsWith("https://") ||
        tab.favIconUrl.startsWith("data:image/"))
    ) {
      faviconUrl = tab.favIconUrl;
    }
  } catch {
    return;
  }

  const prevDomain = lastDomain;
  lastDomain = domain;
  lastTitle = title;

  const key = `${domain}|${title}|${faviconUrl}`;
  if (!force && key === lastSentKey && now - lastSentAt < 2000) {
    return;
  }
  lastSentKey = key;
  lastSentAt = now;

  await api.storage.local.set({
    lastDomain: domain || "(browser page)",
    lastUpdatedAt: now,
  });

  try {
    const res = await fetch(LIVE_ENDPOINT, {
      method: "POST",
      headers: { "Content-Type": "text/plain;charset=UTF-8" },
      body: JSON.stringify({
        domain,
        title,
        favicon_url: faviconUrl,
        browser: typeof browser !== "undefined" ? "firefox" : "chrome",
        is_active: Boolean(domain),
      }),
    });

    if (res.ok) {
      try {
        const data = await res.json();
        if (data && data.close_domain) {
          await closeTabsForDomain(data.close_domain);
        }
      } catch {
        // ignore JSON parse issues
      }
      await flushOfflineQueue();
    } else if (prevDomain && deltaSecs > 0) {
      await bufferOfflineSeconds(prevDomain, deltaSecs);
    }
  } catch {
    // OneDay desktop app is offline — buffer elapsed browsing time locally
    const domainToCredit = prevDomain || domain;
    if (domainToCredit && deltaSecs > 0) {
      await bufferOfflineSeconds(domainToCredit, deltaSecs);
    }
  }
}

api.tabs.onActivated.addListener(() => {
  sendCurrentTab(true);
});

api.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
  if (tab.active && (changeInfo.url || changeInfo.status === "complete" || changeInfo.title)) {
    sendCurrentTab(true);
  }
});

api.windows.onFocusChanged.addListener((windowId) => {
  if (windowId === api.windows.WINDOW_ID_NONE) {
    sendInactive();
  } else {
    sendCurrentTab(true);
  }
});

api.alarms.create("oneday-heartbeat", { periodInMinutes: 0.5 });
api.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "oneday-heartbeat") {
    sendCurrentTab(true);
  }
});

// Poll every 1.5s so "Close tab" responds immediately even if the popup temporarily took focus
setInterval(async () => {
  if (await isPaused()) return;
  try {
    const res = await fetch("http://127.0.0.1:47321/api/health");
    if (res.ok) {
      const data = await res.json();
      if (data && data.close_domain) {
        await closeTabsForDomain(data.close_domain);
      }
    }
  } catch {
    // ignore when app offline
  }
}, 1500);

sendCurrentTab(true);
