// Scour Zero-Cloud Browser Companion — background service worker.
// Communicates strictly with the local `scour native-host` process over stdin/stdout
// Native Messaging (never contacts any cloud server or external API).

const HOST_NAME = "ch.digital4you.scour";
const ext = typeof browser !== "undefined" ? browser : chrome;

function sendNative(payload) {
  return new Promise((resolve, reject) => {
    try {
      ext.runtime.sendNativeMessage(HOST_NAME, payload, (response) => {
        const err = ext.runtime.lastError;
        if (err) {
          reject(new Error(err.message || String(err)));
        } else {
          resolve(response || {});
        }
      });
    } catch (e) {
      reject(e);
    }
  });
}

function summarizeUrlResponse(resp, fallbackUrl) {
  const r = resp && resp.result ? resp.result : (resp || {});
  const listed = Boolean(r.listed || r.verdict === "listed" || (Array.isArray(r.matches) && r.matches.length > 0));
  const heur = r.heuristics || {};
  const score = Number(heur.score != null ? heur.score : (r.score || 0));
  const suspicious = Boolean(r.suspicious || heur.suspicious || score >= 60);
  const verdict = listed ? "listed" : (suspicious ? "suspicious" : "clean");
  const reasons = []
    .concat(Array.isArray(r.matches) ? r.matches.map((m) => m.feed || m.expr || String(m)) : [])
    .concat(Array.isArray(heur.signals) ? heur.signals.map((s) => s.name || s.detail || String(s)) : [])
    .concat(Array.isArray(r.reasons) ? r.reasons : []);
  return {
    listed,
    suspicious,
    verdict,
    score,
    target: r.canonical || r.host || fallbackUrl,
    reasons,
  };
}

function notify(title, message) {
  if (!ext.notifications) return;
  ext.notifications.create({
    type: "basic",
    iconUrl: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'><rect width='64' height='64' rx='14' fill='%230B1220'/><path d='M32 8L12 17v14c0 13 8.5 24 20 27 11.5-3 20-14 20-27V17L32 8z' fill='%2322D3EE'/></svg>",
    title,
    message: String(message || "").slice(0, 240)
  });
}

// Create right-click context menus for links and selected text.
ext.runtime.onInstalled.addListener(() => {
  try {
    ext.contextMenus.removeAll(() => {
      ext.contextMenus.create({
        id: "scour-check-link",
        title: "Scour: Inspect Link Offline",
        contexts: ["link"]
      });
      ext.contextMenus.create({
        id: "scour-check-prompt",
        title: "Scour: Check Selection for Prompt Injection / Stego",
        contexts: ["selection"]
      });
    });
  } catch (_) {}
});

ext.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId === "scour-check-link" && info.linkUrl) {
    try {
      const resp = await sendNative({ action: "url_check", url: info.linkUrl });
      const s = summarizeUrlResponse(resp, info.linkUrl);
      const title = s.verdict === "clean"
        ? "Scour Link Check — Clean"
        : `Scour Warning — ${s.verdict.toUpperCase()} URL`;
      const detail = `${s.target}${s.score ? ` (risk ${s.score})` : ""}${s.reasons.length ? ` — ${s.reasons.slice(0, 2).join(", ")}` : ""}`;
      notify(title, detail);
    } catch (e) {
      notify("Scour Agent Unavailable", e.message);
    }
  } else if (info.menuItemId === "scour-check-prompt" && info.selectionText) {
    try {
      const resp = await sendNative({ action: "prompt_check", text: info.selectionText });
      const alert = Boolean(resp.alert);
      const suspicious = Boolean(resp.suspicious);
      const pct = Math.round(Number(resp.score || 0) * 100);
      const verdict = alert ? "ALERT" : (suspicious ? "SUSPICIOUS" : "CLEAN");
      const findings = Array.isArray(resp.findings) ? resp.findings.map((f) => f.category || f.detail).slice(0, 3) : [];
      notify(
        verdict === "CLEAN" ? "Scour Prompt Shield — Clean" : `Scour Prompt Shield — ${verdict}`,
        verdict === "CLEAN"
          ? "No prompt-injection or invisible Unicode smuggling found."
          : `Risk ${pct}%: ${findings.join(", ") || "hidden injection patterns detected"}`
      );
    } catch (e) {
      notify("Scour Agent Unavailable", e.message);
    }
  }
});

// Inspect newly navigated http(s) pages offline against local Scour URL DB + heuristics.
const recentChecked = new Map();
ext.tabs.onUpdated.addListener(async (tabId, changeInfo, tab) => {
  if (changeInfo.status !== "loading" || !tab.url) return;
  if (!tab.url.startsWith("http://") && !tab.url.startsWith("https://")) return;

  const now = Date.now();
  const prev = recentChecked.get(tab.url) || 0;
  if (now - prev < 30_000) return;
  recentChecked.set(tab.url, now);
  if (recentChecked.size > 256) {
    const oldest = recentChecked.keys().next().value;
    recentChecked.delete(oldest);
  }

  try {
    const resp = await sendNative({ action: "url_check", url: tab.url });
    const s = summarizeUrlResponse(resp, tab.url);
    if (s.listed || s.suspicious) {
      if (ext.action && ext.action.setBadgeText) {
        ext.action.setBadgeText({ tabId, text: "!" });
        ext.action.setBadgeBackgroundColor({ tabId, color: "#EF4444" });
      }
      notify(
        s.listed ? "Scour Phishing Blocklist Hit!" : "Scour Suspicious URL",
        `${s.target} — ${s.reasons.slice(0, 2).join("; ") || s.verdict}`
      );
    } else if (ext.action && ext.action.setBadgeText) {
      ext.action.setBadgeText({ tabId, text: "" });
    }
  } catch (_) {
    // Silent if local agent isn't running yet
  }
});

// Trigger local Scour scan when a browser download completes.
if (ext.downloads && ext.downloads.onChanged) {
  ext.downloads.onChanged.addListener(async (delta) => {
    if (!delta.state || delta.state.current !== "complete") return;
    ext.downloads.search({ id: delta.id }, async (items) => {
      const item = items && items[0];
      if (!item || !item.filename) return;
      try {
        await sendNative({ action: "scan_path", path: item.filename });
      } catch (_) {}
    });
  });
}

// Relay popup requests to native host.
ext.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  sendNative(msg)
    .then((resp) => sendResponse({ ok: true, resp }))
    .catch((err) => sendResponse({ ok: false, error: err.message || String(err) }));
  return true;
});
