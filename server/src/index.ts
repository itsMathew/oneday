import { Hono } from "hono";
import { cors } from "hono/cors";

// ── Worker Bindings ───────────────────────────────────────────────────────────

export interface Env {
  SESSIONS: KVNamespace;
  GOOGLE_CLIENT_ID: string;
  GOOGLE_CLIENT_SECRET: string;
  GOOGLE_REDIRECT_URI?: string;
}

interface StoredSession {
  accessToken: string;
  refreshToken?: string;
  expiresAt: number; // unix seconds
  email?: string;
}

interface PendingState {
  callbackPort?: string;
}

const SCOPES = [
  "https://www.googleapis.com/auth/tasks.readonly",
  "https://www.googleapis.com/auth/calendar.readonly",
  "https://www.googleapis.com/auth/userinfo.email",
].join(" ");

const SESSION_PREFIX = "session:";
const STATE_PREFIX = "oauth_state:";
const SESSION_TTL_SECS = 60 * 60 * 24 * 90; // 90 days

// ── Helpers ───────────────────────────────────────────────────────────────────

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function parseCallbackPort(raw: string | undefined): string | undefined {
  if (!raw || !raw.trim()) return undefined;
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return undefined;
  const port = Number(trimmed);
  if (!Number.isInteger(port) || port < 1 || port > 65535) return undefined;
  return String(port);
}

function randomHex(byteLen: number): string {
  const bytes = new Uint8Array(byteLen);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function resolveRedirectUri(env: Env, reqUrl: string): string {
  if (env.GOOGLE_REDIRECT_URI && env.GOOGLE_REDIRECT_URI.trim()) {
    return env.GOOGLE_REDIRECT_URI.trim();
  }
  const origin = new URL(reqUrl).origin;
  return `${origin}/auth/google/callback`;
}

function extractBearer(authHeader: string | undefined): string | null {
  if (!authHeader) return null;
  const match = authHeader.match(/^Bearer\s+(.+)$/i);
  return match ? match[1].trim() : null;
}

async function getValidAccessToken(
  env: Env,
  sessionToken: string
): Promise<string> {
  const raw = await env.SESSIONS.get(`${SESSION_PREFIX}${sessionToken}`);
  if (!raw) {
    throw new Error("Invalid or expired session");
  }
  const session = JSON.parse(raw) as StoredSession;

  const now = Math.floor(Date.now() / 1000);
  if (session.accessToken && now < session.expiresAt) {
    return session.accessToken;
  }

  if (!session.refreshToken) {
    throw new Error("Session expired and no refresh token available");
  }

  const body = new URLSearchParams({
    client_id: env.GOOGLE_CLIENT_ID,
    client_secret: env.GOOGLE_CLIENT_SECRET,
    refresh_token: session.refreshToken,
    grant_type: "refresh_token",
  });

  const res = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: body.toString(),
  });

  if (!res.ok) {
    const errText = await res.text();
    throw new Error(`Failed to refresh Google token: ${errText}`);
  }

  const data = (await res.json()) as {
    access_token: string;
    expires_in?: number;
  };

  session.accessToken = data.access_token;
  session.expiresAt = now + (data.expires_in ?? 3600) - 60;
  await env.SESSIONS.put(
    `${SESSION_PREFIX}${sessionToken}`,
    JSON.stringify(session),
    { expirationTtl: SESSION_TTL_SECS }
  );

  return session.accessToken;
}

function suggestCategory(title: string): "Building" | "Learning" {
  const lower = title.toLowerCase();
  if (
    lower.includes("read") ||
    lower.includes("study") ||
    lower.includes("learn") ||
    lower.includes("course") ||
    lower.includes("lecture") ||
    lower.includes("book") ||
    lower.includes("notes")
  ) {
    return "Learning";
  }
  return "Building";
}

function formatWhenLabel(
  raw: string | undefined,
  fallback: string,
  timeZone?: string
): string {
  if (!raw) return fallback;
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return fallback;
  const tzOption = timeZone ? { timeZone } : {};
  try {
    if (raw.includes("T")) {
      return date.toLocaleString("en-US", {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
        ...tzOption,
      });
    }
    return date.toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
      ...tzOption,
    });
  } catch {
    return date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  }
}

// ── Hono App ──────────────────────────────────────────────────────────────────

const app = new Hono<{ Bindings: Env }>();

app.use("*", cors());

app.get("/health", (c) => {
  return c.json({
    ok: true,
    app: "OneDay",
    configured: Boolean(c.env.GOOGLE_CLIENT_ID && c.env.GOOGLE_CLIENT_SECRET),
  });
});

// 1. Start Google OAuth
app.get("/auth/google/start", async (c) => {
  if (!c.env.GOOGLE_CLIENT_ID || !c.env.GOOGLE_CLIENT_SECRET) {
    return c.text(
      "Worker missing GOOGLE_CLIENT_ID or GOOGLE_CLIENT_SECRET",
      500
    );
  }

  const rawPort = c.req.query("callback_port");
  const callbackPort = parseCallbackPort(rawPort);
  if (rawPort && !callbackPort) {
    return c.text("Invalid callback_port", 400);
  }
  const state = randomHex(24);
  const stateData: PendingState = { callbackPort };

  await c.env.SESSIONS.put(`${STATE_PREFIX}${state}`, JSON.stringify(stateData), {
    expirationTtl: 900, // 15 minutes
  });

  const redirectUri = resolveRedirectUri(c.env, c.req.url);
  const params = new URLSearchParams({
    client_id: c.env.GOOGLE_CLIENT_ID,
    redirect_uri: redirectUri,
    response_type: "code",
    scope: SCOPES,
    access_type: "offline",
    prompt: "consent",
    state,
  });

  return c.redirect(
    `https://accounts.google.com/o/oauth2/v2/auth?${params.toString()}`
  );
});

// 2. Google OAuth Callback
app.get("/auth/google/callback", async (c) => {
  const code = c.req.query("code");
  const state = c.req.query("state");
  const error = c.req.query("error");

  let stateEntry: PendingState | null = null;
  if (state) {
    const rawState = await c.env.SESSIONS.get(`${STATE_PREFIX}${state}`);
    if (rawState) {
      stateEntry = JSON.parse(rawState) as PendingState;
      await c.env.SESSIONS.delete(`${STATE_PREFIX}${state}`);
    }
  }

  if (error || !code || !stateEntry) {
    const msg = error || "Invalid or missing OAuth state/code";
    if (stateEntry?.callbackPort) {
      return c.redirect(
        `http://127.0.0.1:${stateEntry.callbackPort}/callback?error=${encodeURIComponent(msg)}`
      );
    }
    return c.html(
      `<html><body style="font-family:sans-serif;padding:40px;"><h2>Authorization failed</h2><p>${escapeHtml(msg)}</p></body></html>`,
      400
    );
  }

  const redirectUri = resolveRedirectUri(c.env, c.req.url);
  const tokenBody = new URLSearchParams({
    code,
    client_id: c.env.GOOGLE_CLIENT_ID,
    client_secret: c.env.GOOGLE_CLIENT_SECRET,
    redirect_uri: redirectUri,
    grant_type: "authorization_code",
  });

  const tokenRes = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: tokenBody.toString(),
  });

  if (!tokenRes.ok) {
    const errText = await tokenRes.text();
    return c.text(`Token exchange failed: ${errText}`, 500);
  }

  const tokenJson = (await tokenRes.json()) as {
    access_token: string;
    refresh_token?: string;
    expires_in?: number;
  };

  let email: string | undefined;
  try {
    const infoRes = await fetch(
      "https://www.googleapis.com/oauth2/v2/userinfo",
      {
        headers: { Authorization: `Bearer ${tokenJson.access_token}` },
      }
    );
    if (infoRes.ok) {
      const info = (await infoRes.json()) as { email?: string };
      email = info.email;
    }
  } catch {
    // non-fatal
  }

  const sessionToken = randomHex(32);
  const now = Math.floor(Date.now() / 1000);
  const session: StoredSession = {
    accessToken: tokenJson.access_token,
    refreshToken: tokenJson.refresh_token,
    expiresAt: now + (tokenJson.expires_in ?? 3600) - 60,
    email,
  };

  await c.env.SESSIONS.put(
    `${SESSION_PREFIX}${sessionToken}`,
    JSON.stringify(session),
    { expirationTtl: SESSION_TTL_SECS }
  );

  if (stateEntry.callbackPort) {
    const cb = new URL(
      `http://127.0.0.1:${stateEntry.callbackPort}/callback`
    );
    cb.searchParams.set("session_token", sessionToken);
    if (email) cb.searchParams.set("email", email);
    return c.redirect(cb.toString());
  }

  return c.html(
    `<html><body style="font-family:sans-serif;background:#FAF7F2;color:#221E19;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;"><div style="text-align:center"><h2>Connected to OneDay</h2><p>You can close this tab and return to the app.</p></div></body></html>`
  );
});

// 3. Logout / Revoke
app.post("/auth/logout", async (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (token) {
    await c.env.SESSIONS.delete(`${SESSION_PREFIX}${token}`);
  }
  return c.json({ ok: true });
});

// 4. Current user status
app.get("/api/me", async (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (!token) {
    return c.json({ error: "Unauthorized" }, 401);
  }
  const raw = await c.env.SESSIONS.get(`${SESSION_PREFIX}${token}`);
  if (!raw) {
    return c.json({ error: "Unauthorized" }, 401);
  }
  const session = JSON.parse(raw) as StoredSession;
  return c.json({
    connected: true,
    email: session.email ?? null,
  });
});

// 5. Fetch pending Google Tasks + upcoming Google Calendar events
app.get("/api/upcoming", async (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (!token) {
    return c.json({ error: "Unauthorized" }, 401);
  }

  try {
    const accessToken = await getValidAccessToken(c.env, token);
    const now = new Date();
    const timeMin = now.toISOString();
    const timeMax = new Date(
      now.getTime() + 7 * 24 * 60 * 60 * 1000
    ).toISOString();

    const tasksUrl = new URL(
      "https://tasks.googleapis.com/tasks/v1/lists/@default/tasks"
    );
    tasksUrl.searchParams.set("showCompleted", "false");
    tasksUrl.searchParams.set("showHidden", "false");
    tasksUrl.searchParams.set("maxResults", "25");

    const calUrl = new URL(
      "https://www.googleapis.com/calendar/v3/calendars/primary/events"
    );
    calUrl.searchParams.set("timeMin", timeMin);
    calUrl.searchParams.set("timeMax", timeMax);
    calUrl.searchParams.set("singleEvents", "true");
    calUrl.searchParams.set("eventTypes", "default");
    calUrl.searchParams.set("orderBy", "startTime");
    calUrl.searchParams.set("maxResults", "25");

    const [tasksRes, calRes] = await Promise.all([
      fetch(tasksUrl, {
        headers: { Authorization: `Bearer ${accessToken}` },
      }),
      fetch(calUrl, {
        headers: { Authorization: `Bearer ${accessToken}` },
      }),
    ]);

    const timeZone = c.req.query("tz")?.trim() || undefined;

    if (tasksRes.status === 401 || calRes.status === 401) {
      return c.json({ error: "Google authorization expired" }, 401);
    }

    if (!tasksRes.ok && !calRes.ok) {
      return c.json(
        {
          error: `Upstream Google API error (tasks=${tasksRes.status}, calendar=${calRes.status})`,
        },
        502
      );
    }

    const items: Array<{
      id: string;
      source: "task" | "calendar";
      title: string;
      when_label: string;
      when_iso?: string;
      notes: string;
      suggested_category: "Building" | "Learning";
    }> = [];

    if (tasksRes.ok) {
      const tJson = (await tasksRes.json()) as {
        items?: Array<{
          id: string;
          title?: string;
          notes?: string;
          due?: string;
          status?: string;
        }>;
      };
      for (const t of tJson.items ?? []) {
        if (t.status === "completed") continue;
        const title = (t.title ?? "").trim();
        if (!title) continue;
        items.push({
          id: `task:${t.id}`,
          source: "task",
          title,
          when_label: formatWhenLabel(t.due, "Pending task", timeZone),
          when_iso: t.due,
          notes: t.notes ?? "",
          suggested_category: suggestCategory(title),
        });
      }
    }

    if (calRes.ok) {
      const cJson = (await calRes.json()) as {
        items?: Array<{
          id: string;
          summary?: string;
          description?: string;
          status?: string;
          eventType?: string;
          start?: { dateTime?: string; date?: string };
        }>;
      };
      for (const ev of cJson.items ?? []) {
        if (ev.status === "cancelled") continue;
        if (ev.eventType && ev.eventType !== "default") continue;
        // Skip all-day events (birthdays, OOO, reminders without a specific start time)
        if (!ev.start?.dateTime) continue;
        const title = (ev.summary ?? "").trim();
        if (!title) continue;
        if (/\bbirthday\b/i.test(title)) continue;
        const rawTime = ev.start.dateTime;
        items.push({
          id: `cal:${ev.id}`,
          source: "calendar",
          title,
          when_label: formatWhenLabel(rawTime, "Upcoming event", timeZone),
          when_iso: rawTime,
          notes: ev.description ?? "",
          suggested_category: suggestCategory(title),
        });
      }
    }

    return c.json({ items });
  } catch (err) {
    return c.json(
      { error: err instanceof Error ? err.message : "Failed to fetch items" },
      500
    );
  }
});

export default app;
