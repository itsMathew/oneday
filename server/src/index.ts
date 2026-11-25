import "dotenv/config";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { cors } from "hono/cors";

// ── Config ────────────────────────────────────────────────────────────────────

const PORT = Number(process.env.PORT || 8787);
const GOOGLE_CLIENT_ID = process.env.GOOGLE_CLIENT_ID || "";
const GOOGLE_CLIENT_SECRET = process.env.GOOGLE_CLIENT_SECRET || "";
const GOOGLE_REDIRECT_URI =
  process.env.GOOGLE_REDIRECT_URI ||
  `http://127.0.0.1:${PORT}/auth/google/callback`;

const SCOPES = [
  "https://www.googleapis.com/auth/tasks.readonly",
  "https://www.googleapis.com/auth/calendar.readonly",
  "https://www.googleapis.com/auth/userinfo.email",
].join(" ");

// ── Simple Persistent Token Store ─────────────────────────────────────────────

interface StoredSession {
  accessToken: string;
  refreshToken?: string;
  expiresAt: number; // unix seconds
  email?: string;
}

const DATA_DIR = path.resolve(process.cwd(), "data");
const STORE_PATH = path.join(DATA_DIR, "sessions.json");

function loadSessions(): Record<string, StoredSession> {
  try {
    if (!fs.existsSync(STORE_PATH)) return {};
    return JSON.parse(fs.readFileSync(STORE_PATH, "utf-8"));
  } catch {
    return {};
  }
}

function saveSessions(sessions: Record<string, StoredSession>): void {
  fs.mkdirSync(DATA_DIR, { recursive: true });
  fs.writeFileSync(STORE_PATH, JSON.stringify(sessions, null, 2), "utf-8");
}

const sessions: Record<string, StoredSession> = loadSessions();

// Ephemeral OAuth state map: state -> { callbackPort, createdAt }
const pendingStates = new Map<
  string,
  { callbackPort?: string; createdAt: number }
>();

// ── Helpers ───────────────────────────────────────────────────────────────────

async function getValidAccessToken(sessionId: string): Promise<string> {
  const session = sessions[sessionId];
  if (!session) {
    throw new Error("Invalid or expired session");
  }

  const now = Math.floor(Date.now() / 1000);
  if (session.accessToken && now < session.expiresAt) {
    return session.accessToken;
  }

  if (!session.refreshToken) {
    throw new Error("Session expired and no refresh token available");
  }

  const body = new URLSearchParams({
    client_id: GOOGLE_CLIENT_ID,
    client_secret: GOOGLE_CLIENT_SECRET,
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
  saveSessions(sessions);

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

function formatWhenLabel(raw: string | undefined, fallback: string): string {
  if (!raw) return fallback;
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return fallback;
  if (raw.includes("T")) {
    return date.toLocaleString("en-US", {
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  }
  return date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

function extractBearer(authHeader: string | undefined): string | null {
  if (!authHeader) return null;
  const match = authHeader.match(/^Bearer\s+(.+)$/i);
  return match ? match[1].trim() : null;
}

// ── Hono App ──────────────────────────────────────────────────────────────────

const app = new Hono();

app.use("*", cors());

app.get("/health", (c) => {
  return c.json({
    ok: true,
    configured: Boolean(GOOGLE_CLIENT_ID && GOOGLE_CLIENT_SECRET),
  });
});

// 1. Start Google OAuth
app.get("/auth/google/start", (c) => {
  if (!GOOGLE_CLIENT_ID || !GOOGLE_CLIENT_SECRET) {
    return c.text(
      "Server missing GOOGLE_CLIENT_ID or GOOGLE_CLIENT_SECRET in .env",
      500
    );
  }

  const callbackPort = c.req.query("callback_port");
  const state = crypto.randomBytes(24).toString("hex");
  pendingStates.set(state, {
    callbackPort,
    createdAt: Date.now(),
  });

  // Clean up stale states (> 15 mins)
  for (const [k, v] of pendingStates.entries()) {
    if (Date.now() - v.createdAt > 15 * 60 * 1000) {
      pendingStates.delete(k);
    }
  }

  const params = new URLSearchParams({
    client_id: GOOGLE_CLIENT_ID,
    redirect_uri: GOOGLE_REDIRECT_URI,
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

  const stateEntry = state ? pendingStates.get(state) : undefined;
  if (state) pendingStates.delete(state);

  if (error || !code || !stateEntry) {
    const msg = error || "Invalid or missing OAuth state/code";
    if (stateEntry?.callbackPort) {
      return c.redirect(
        `http://127.0.0.1:${stateEntry.callbackPort}/callback?error=${encodeURIComponent(msg)}`
      );
    }
    return c.html(
      `<html><body style="font-family:sans-serif;padding:40px;"><h2>Authorization failed</h2><p>${msg}</p></body></html>`,
      400
    );
  }

  const tokenBody = new URLSearchParams({
    code,
    client_id: GOOGLE_CLIENT_ID,
    client_secret: GOOGLE_CLIENT_SECRET,
    redirect_uri: GOOGLE_REDIRECT_URI,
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

  const sessionToken = crypto.randomBytes(32).toString("hex");
  const now = Math.floor(Date.now() / 1000);

  sessions[sessionToken] = {
    accessToken: tokenJson.access_token,
    refreshToken: tokenJson.refresh_token,
    expiresAt: now + (tokenJson.expires_in ?? 3600) - 60,
    email,
  };
  saveSessions(sessions);

  if (stateEntry.callbackPort) {
    const cb = new URL(
      `http://127.0.0.1:${stateEntry.callbackPort}/callback`
    );
    cb.searchParams.set("session_token", sessionToken);
    if (email) cb.searchParams.set("email", email);
    return c.redirect(cb.toString());
  }

  return c.html(
    `<html><body style="font-family:sans-serif;background:#FAF7F2;color:#221E19;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;"><div style="text-align:center"><h2>Connected to One Day</h2><p>You can close this tab and return to the app.</p></div></body></html>`
  );
});

// 3. Logout / Revoke
app.post("/auth/logout", (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (token && sessions[token]) {
    delete sessions[token];
    saveSessions(sessions);
  }
  return c.json({ ok: true });
});

// 4. Current user status
app.get("/api/me", (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (!token || !sessions[token]) {
    return c.json({ error: "Unauthorized" }, 401);
  }
  return c.json({
    connected: true,
    email: sessions[token].email ?? null,
  });
});

// 5. Fetch pending Google Tasks + upcoming Google Calendar events
app.get("/api/upcoming", async (c) => {
  const token = extractBearer(c.req.header("Authorization"));
  if (!token || !sessions[token]) {
    return c.json({ error: "Unauthorized" }, 401);
  }

  try {
    const accessToken = await getValidAccessToken(token);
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

    const items: Array<{
      id: string;
      source: "task" | "calendar";
      title: string;
      when_label: string;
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
          when_label: formatWhenLabel(t.due, "Pending task"),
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
          start?: { dateTime?: string; date?: string };
        }>;
      };
      for (const ev of cJson.items ?? []) {
        if (ev.status === "cancelled") continue;
        const title = (ev.summary ?? "").trim();
        if (!title) continue;
        const rawTime = ev.start?.dateTime ?? ev.start?.date;
        items.push({
          id: `cal:${ev.id}`,
          source: "calendar",
          title,
          when_label: formatWhenLabel(rawTime, "Upcoming event"),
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

// ── Start Server ──────────────────────────────────────────────────────────────

console.log(`One Day Google Backend listening on http://127.0.0.1:${PORT}`);
serve({
  fetch: app.fetch,
  port: PORT,
});
