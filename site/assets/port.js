/* One port: who plays it, how it runs, on what, and what people say. */
"use strict";
(() => {
  const { $, el, n, one, has, get, link, day, span, plural } = VB;
  const id = new URLSearchParams(location.search).get("id") || "";
  let detail = null, reviews = [], shown = 10, os = "", measure = "players";

  function missing(text) {
    $("name").textContent = "No such port";
    $("about").replaceChildren(text + " ", link("index.html", "See every port", "strong"));
    $("found").hidden = true;
  }

  function top(port) {
    document.title = port.name + ": Vice Board";
    $("name").textContent = port.name;
    const about = [];
    if (port.gpu) about.push("For " + String(port.gpu).split("/").map((g) => g === "INTEL" ? "Intel" : g).join(", ").replace(/, ([^,]*)$/, " and $1"));
    if (port.gone) about.push("its source was taken down");
    if (port.last_review) about.push("last review " + VB.ago(port.last_review));
    $("about").textContent = about.join(", ") || "A community port";
    const tools = $("actions");
    tools.replaceChildren(link("compare.html#" + encodeURIComponent(port.id), "Compare", "btn"));
    const cells = [
      [n(port.playing), "playing now", detail?.peak ? "most at once: " + n(detail.peak.count) + ", " + VB.date(detail.peak.at) : ""],
      [port.verdict ? one(port.verdict) + " / 5" : "–", "verdict", port.week_reviews ? plural(port.week_reviews, "review") + " this week" : "no reviews this week"],
      [port.avg_fps ? n(port.avg_fps) : "–", "average fps", "from reviews"],
      [n(port.hours), "hours played", detail ? plural(detail.players_ever, "player") + " in all" : ""],
      [detail?.median_minutes ? span(detail.median_minutes * 60) : "–", "usual run", "half last longer"],
      [has(port.score) && port.score ? port.score + "%" : "–", "progress", port.watch ? "tested by PortWatch" : ""],
    ];
    $("figures").replaceChildren(...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b))));
    VB.bars($("issues"), Object.entries(port.issues || {}).map(([k, v]) => ({ label: VB.ISSUES[k] || k, value: v })).sort((a, b) => b.value - a.value), { empty: "No problems named yet." });
    VB.bars($("stages"), Object.keys(VB.STAGES).map((k) => ({ label: VB.STAGES[k], value: port.stages?.[k] || 0 })).filter((r) => r.value), { empty: "No review said yet." });
    if (port.distros?.length) {
      $("distros-box").hidden = false;
      VB.bars($("distros"), port.distros.slice(0, 10).map((d) => ({ label: d.name, value: d.count })));
    }
    if (port.watch && (port.watch.reports || port.watch.features)) {
      const w = port.watch;
      $("watch-box").hidden = false;
      $("watch-note").textContent = `${plural(w.reports, "report")} from ${plural(w.testers, "tester")}, on a mid-range PC.`;
      const facts = el("dl", "facts");
      const add = (a, b) => b && facts.append(el("div", "", el("dt", "", a), el("dd", "", b)));
      add("Frame rate", w.fps ? n(w.fps, 1) + " fps" : "");
      add("Picture", w.picture ? w.picture + "% right" : "");
      add("Video memory", w.vram_gb ? n(w.vram_gb, 1) + " GB" : "");
      add("Memory", w.ram_gb ? n(w.ram_gb, 1) + " GB" : "");
      const parts = el("div");
      parts.style.marginTop = "18px";
      $("watch").replaceChildren(facts, parts);
      const rows = Object.entries(w.features || {}).filter(([, v]) => v > 0).sort((a, b) => a[1] - b[1]);
      if (rows.length) VB.bars(parts, rows.map(([k, v]) => ({ label: k === "hud" ? "On-screen display" : k === "raytracing" ? "Ray tracing" : k[0].toUpperCase() + k.slice(1), value: v * 100, text: Math.round(v * 100) + "%" })));
    }
    if (port.downloads?.length) {
      $("files-box").hidden = false;
      $("files").replaceChildren(...port.downloads.map((f) => el("p", "", link(f.url, f.label || f.name || "Download"))));
    }
  }

  function days() {
    const rows = detail.days, word = { players: "Players", hours: "Hours", runs: "Runs" }[measure];
    VB.columns($("days"), { label: word + " each day", labels: rows.map((d) => day(d.day)), long: rows.map((d) => day(d.day, true)), height: 230,
      digits: measure === "hours" ? 1 : 0, series: [{ name: word, colour: "#7B5CFF", values: rows.map((d) => d[measure]) }] });
  }

  function cards(q) {
    const words = q.trim().toLowerCase();
    const found = detail.cards.filter((c) => !words || c.name.toLowerCase().includes(words) || VB.gpu(c.name).toLowerCase().includes(words));
    VB.table($("cards"), { limit: 10, sort: { key: "reviews" }, rows: found, empty: "No review of this port from such a card yet.", cols: [
      { key: "name", label: "Card", cell: (r) => link("pc.html#" + encodeURIComponent(VB.gpu(r.name)), VB.gpu(r.name), "strong") },
      { key: "reviews", label: "Reviews", num: true },
      { key: "fps", label: "Fps", num: true, cell: (r) => r.fps ? n(r.fps) : null },
      { key: "verdict", label: "Verdict", num: true, cell: (r) => VB.rating(r.verdict, r.rated) },
    ] });
  }

  function drawReviews() {
    const rows = reviews.filter((r) => !os || r.os === os);
    if (!rows.length) VB.empty($("reviews"), os ? "No review from " + VB.osName(os) + " yet." : "Nobody has reviewed this port yet. You can, from the launcher after a run.");
    else $("reviews").replaceChildren(...rows.slice(0, shown).map((r) => VB.review(r)));
    $("review-more").hidden = rows.length <= shown;
  }

  function more() {
    days();
    VB.week($("week"), detail.week);
    VB.columns($("lengths"), { label: "Runs by length", first: "Length", labels: detail.lengths.map((l) => l.label.replace(" min", "").replace("Under ", "<").replace("Over 2 h", ">2 h").replace(" to ", "-")), long: detail.lengths.map((l) => l.label), height: 190,
      series: [{ name: "Runs", colour: "#7B5CFF", values: detail.lengths.map((l) => l.runs) }] });
    cards($("card-find").value);
    VB.spread($("spread"), detail.verdict);
    const systems = detail.systems.filter((s) => ["windows", "linux", "macos"].includes(s.name));
    if (systems.length) VB.table($("systems"), { rows: systems, cols: [
      { key: "name", label: "System", sort: false, cell: (r) => VB.osName(r.name) },
      { key: "reviews", label: "Reviews", num: true, sort: false },
      { key: "fps", label: "Fps", num: true, sort: false, cell: (r) => r.fps ? n(r.fps) : null },
      { key: "verdict", label: "Verdict", num: true, sort: false, cell: (r) => r.verdict ? one(r.verdict) : null },
    ] });
    else $("systems-box").hidden = true;
    if (detail.builds.length) {
      $("builds-box").hidden = false;
      VB.table($("builds"), { rows: detail.builds, limit: 6, cols: [
        { key: "name", label: "Build", sort: false, cell: (r) => { const s = el("span", "", r.name.length > 16 ? r.name.slice(0, 15) + "…" : r.name); s.title = r.name; return s; } },
        { key: "reviews", label: "Reviews", num: true, sort: false },
        { key: "fps", label: "Fps", num: true, sort: false, cell: (r) => r.fps ? n(r.fps) : null },
        { key: "verdict", label: "Verdict", num: true, sort: false, cell: (r) => r.verdict ? one(r.verdict) : null },
      ] });
    }
  }

  (async () => {
    if (!id) return missing("This address names no port.");
    let board;
    try {
      const jobs = [get("/api/board"), get("/api/port?id=" + encodeURIComponent(id)).catch(() => null)];
      board = await jobs[0];
      detail = await jobs[1];
    } catch (error) { VB.failed(error); return missing("The board cannot be reached right now."); }
    const port = board.ports.find((p) => p.id === id);
    if (!port) return missing("It may have been renamed or left the list.");
    top(port);
    if (detail) more();
    else for (const part of ["days", "week", "lengths", "cards", "spread", "systems"]) VB.empty($(part), "Not available right now.");
    get("/api/reviews/all").then((all) => {
      reviews = all.reviews.filter((r) => r.port === id);
      drawReviews();
    }).catch(() => get("/api/reviews?port=" + encodeURIComponent(id)).then((r) => { reviews = r.reviews; drawReviews(); }).catch(() => VB.empty($("reviews"), "The reviews cannot be read right now.")));
    get("/api/mods").then((got) => {
      $("mods-all").href = "mods.html?port=" + encodeURIComponent(id);
      $("mods-box").hidden = !VB.mods($("mods"), $("mods-note"), got, id);
    }).catch(() => {});
    get("/api/sessions").then((all) => {
      const mine = all.sessions.filter((s) => s.port === id).slice(0, 6);
      if (!mine.length) return;
      $("sessions-box").hidden = false;
      VB.table($("sessions"), { rows: mine, sort: { key: "started" }, click: (r) => { location.href = "sessions.html?session=" + encodeURIComponent(r.sid); }, cols: [
        { key: "started", label: "When", num: false, cell: (r) => link("sessions.html?session=" + encodeURIComponent(r.sid), VB.ago(r.started), "strong") },
        { key: "machine", label: "Machine", low: true, cell: (r) => VB.gpu(String(r.machine || "").split(" · ")[0]) },
        { key: "seconds", label: "Length", num: true, cell: (r) => span(r.seconds) },
        { key: "avg", label: "Average fps", num: true, cell: (r) => r.avg ? one(r.avg) : null },
        { key: "low1", label: "1% low", num: true, cell: (r) => r.low1 ? one(r.low1) : null },
      ] });
    }).catch(() => {});
  })();

  VB.every(async () => {
    if (!detail) return;
    const [board, fresh, all, got] = await Promise.all([get("/api/board"), get("/api/port?id=" + encodeURIComponent(id)), get("/api/reviews/all"), get("/api/mods")]);
    const port = board.ports.find((p) => p.id === id);
    if (!port) return;
    detail = fresh;
    top(port);
    more();
    reviews = all.reviews.filter((r) => r.port === id);
    drawReviews();
    $("mods-box").hidden = !VB.mods($("mods"), $("mods-note"), got, id);
  });

  VB.choice("measure", (v) => { measure = v; if (detail) days(); });
  VB.choice("review-os", (v) => { os = v; shown = 10; drawReviews(); });
  $("card-find").addEventListener("input", (event) => { if (detail) cards(event.target.value); });
  $("review-more").onclick = () => { shown += 15; drawReviews(); };
})();
