const api = typeof browser !== "undefined" ? browser : chrome;

const statusBadge = document.getElementById("statusBadge");
const domainText = document.getElementById("domainText");
const bufferText = document.getElementById("bufferText");
const toggleBtn = document.getElementById("toggleBtn");

async function refresh() {
  try {
    const res = await fetch("http://127.0.0.1:47321/api/health");
    if (res.ok) {
      statusBadge.textContent = "Connected";
      statusBadge.className = "badge";
    } else {
      throw new Error("not ok");
    }
  } catch {
    statusBadge.textContent = "App Offline";
    statusBadge.className = "badge offline";
  }

  const stored = await api.storage.local.get(["lastDomain", "paused", "offlineQueue"]);
  const paused = Boolean(stored && stored.paused);
  domainText.textContent = paused
    ? "Paused"
    : (stored && stored.lastDomain) || "No active website";

  const queue = Array.isArray(stored?.offlineQueue) ? stored.offlineQueue : [];
  const bufferedSecs = queue.reduce((sum, item) => sum + (item.seconds || 0), 0);
  if (bufferedSecs > 0) {
    const mins = Math.max(1, Math.round(bufferedSecs / 60));
    bufferText.style.display = "block";
    bufferText.textContent = `Buffered offline: ${mins}m (syncs when One Day opens)`;
  } else {
    bufferText.style.display = "none";
  }

  toggleBtn.textContent = paused ? "Resume Tracking" : "Pause Tracking";
  toggleBtn.className = paused ? "paused" : "";
}

toggleBtn.addEventListener("click", async () => {
  const stored = await api.storage.local.get("paused");
  const nextPaused = !Boolean(stored && stored.paused);
  await api.storage.local.set({ paused: nextPaused });
  await refresh();
});

refresh();
