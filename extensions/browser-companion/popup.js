const ext = typeof browser !== "undefined" ? browser : chrome;

function askBackground(msg) {
  return new Promise((resolve) => {
    ext.runtime.sendMessage(msg, (reply) => {
      resolve(reply || { ok: false, error: "No response from extension background" });
    });
  });
}

async function init() {
  const pill = document.getElementById("agent-pill");
  const tabUrlEl = document.getElementById("tab-url");
  const urlResEl = document.getElementById("url-result");

  const st = await askBackground({ action: "status" });
  if (st.ok && st.resp && !st.resp.error && (st.resp.status === "ok" || st.resp.version)) {
    const ver = st.resp.version || "local";
    pill.textContent = `Agent v${ver}`;
    pill.classList.add("safe");
  } else {
    pill.textContent = "Agent Offline";
    pill.classList.add("danger");
  }

  ext.tabs.query({ active: true, currentWindow: true }, async (tabs) => {
    const url = tabs && tabs[0] && tabs[0].url;
    if (!url || (!url.startsWith("http://") && !url.startsWith("https://"))) {
      tabUrlEl.textContent = url || "(internal page)";
      urlResEl.textContent = "Internal browser page — skipped.";
      return;
    }
    tabUrlEl.textContent = url;
    const res = await askBackground({ action: "url_check", url });
    if (!res.ok || !res.resp || res.resp.error) {
      urlResEl.textContent = `Could not inspect URL: ${res.error || (res.resp && res.resp.error) || "offline"}`;
      return;
    }
    const r = res.resp.result || res.resp;
    const listed = Boolean(r.listed || r.verdict === "listed" || (Array.isArray(r.matches) && r.matches.length > 0));
    const heur = r.heuristics || {};
    const score = Number(heur.score != null ? heur.score : (r.score || 0));
    const suspicious = Boolean(r.suspicious || heur.suspicious || score >= 60);
    const verdict = listed ? "LISTED" : (suspicious ? "SUSPICIOUS" : "CLEAN");
    const reasons = []
      .concat(Array.isArray(r.matches) ? r.matches.map((m) => m.feed || m.expr || String(m)) : [])
      .concat(Array.isArray(heur.signals) ? heur.signals.map((s) => s.name || s.detail || String(s)) : []);
    urlResEl.textContent = `Verdict: ${verdict} (risk ${score})${reasons.length ? " — " + reasons.slice(0, 3).join(" · ") : ""}`;
    urlResEl.style.color = verdict === "CLEAN" ? "#22c55e" : "#ef4444";
  });

  document.getElementById("btn-prompt").addEventListener("click", async () => {
    const text = document.getElementById("prompt-input").value;
    const out = document.getElementById("prompt-result");
    if (!text.trim()) {
      out.textContent = "Enter text first.";
      return;
    }
    out.textContent = "Scanning…";
    const res = await askBackground({ action: "prompt_check", text });
    if (!res.ok || !res.resp || res.resp.error) {
      out.textContent = `Error: ${res.error || (res.resp && res.resp.error) || "failed"}`;
      return;
    }
    const d = res.resp;
    const pct = Math.round(Number(d.score || 0) * 100);
    const verdict = d.alert ? "ALERT" : (d.suspicious ? "SUSPICIOUS" : "CLEAN");
    const sigs = Array.isArray(d.findings) ? d.findings.map((f) => f.category || f.detail).slice(0, 3) : [];
    out.textContent = `${verdict} (risk ${pct}%)${sigs.length ? " — " + sigs.join(", ") : ""}`;
    out.style.color = verdict === "CLEAN" ? "#22c55e" : (d.alert ? "#ef4444" : "#f59e0b");
  });
}

document.addEventListener("DOMContentLoaded", init);
