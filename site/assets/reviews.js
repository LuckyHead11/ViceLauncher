/* Every review, searchable. */
"use strict";
(() => {
  const { $, el, n, get, plural } = VB;
  const state = { verdict: 0, shown: 20 };
  let all = [], total = 0;

  function match() {
    const words = $("q").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const port = $("port").value, os = $("os").value, issue = $("issue").value;
    return all.filter((r) => (!port || r.port === port) && (!os || r.os === os) && (!issue || r.issues?.includes(issue))
      && words.every((w) => `${r.gpu} ${r.cpu} ${r.build || ""} ${r.name}`.toLowerCase().includes(w)));
  }
  /* Ports change fast, so a verdict only counts the last seven days. */
  const recent = (r) => r.at * 1000 > Date.now() - 7 * 86400000;
  function draw() {
    const base = match();
    const rows = base.filter((r) => !state.verdict || (recent(r) && r.verdict === state.verdict));
    const order = { new: (a, b) => b.at - a.at, best: (a, b) => b.verdict - a.verdict || b.at - a.at, worst: (a, b) => a.verdict - b.verdict || b.at - a.at, fps: (a, b) => (b.fps || 0) - (a.fps || 0) }[$("order").value];
    rows.sort(order);
    const week = rows.filter(recent);
    const fps = rows.filter((r) => r.fps > 1);
    $("count").textContent = rows.length ? `${plural(rows.length, "review")}${rows.length < total ? " of " + n(total) : ""}` + (week.length ? `, ${VB.one(week.reduce((t, r) => t + r.verdict, 0) / week.length)} of 5 this week` : "") + (fps.length ? `, ${n(fps.reduce((t, r) => t + r.fps, 0) / fps.length)} fps` : "") : "";
    if (rows.length) $("list").replaceChildren(...rows.slice(0, state.shown).map((r) => VB.review(r, true)));
    else VB.empty($("list"), "No review matches. Take a filter away to see more.");
    $("more").hidden = rows.length <= state.shown;
    const verdict = {};
    for (const r of base.filter(recent)) verdict[r.verdict] = (verdict[r.verdict] || 0) + 1;
    VB.spread($("spread"), verdict, (v) => { state.verdict = v; state.shown = 20; draw(); }, state.verdict);
    const issues = {}, ports = {}, days = {};
    for (const r of rows) {
      for (const i of r.issues || []) issues[i] = (issues[i] || 0) + 1;
      if (recent(r)) {
        (ports[r.port] ||= { name: r.name, sum: 0, count: 0 }).count++;
        ports[r.port].sum += r.verdict;
      }
      const key = new Date(r.at * 1000).toISOString().slice(0, 10);
      days[key] = (days[key] || 0) + 1;
    }
    VB.bars($("issues"), Object.entries(issues).sort((a, b) => b[1] - a[1]).map(([k, v]) => ({ label: VB.ISSUES[k] || k, value: v, text: Math.round(v * 100 / rows.length) + "%", title: `${VB.ISSUES[k] || k}: ${v} of ${rows.length} reviews` })), { empty: "None named." });
    VB.bars($("ports"), Object.entries(ports).filter(([, p]) => p.count >= 5).map(([id, p]) => ({ label: p.name, value: p.sum / p.count, text: VB.one(p.sum / p.count), href: "port.html?id=" + encodeURIComponent(id), title: `${p.name}: ${VB.one(p.sum / p.count)} of 5 from ${p.count} reviews` })).sort((a, b) => b.value - a.value).slice(0, 10), { empty: "No port has five this week." });
    const span = [];
    for (let i = 20; i >= 0; i--) span.push(new Date(Date.now() - i * 86400000).toISOString().slice(0, 10));
    VB.columns($("days"), { label: "Reviews each day", height: 170, labels: span.map((d) => VB.day(d)), long: span.map((d) => VB.day(d, true)), series: [{ name: "Reviews", colour: "#7B5CFF", values: span.map((d) => days[d] || 0) }] });
  }
  (async () => {
    try { const got = await get("/api/reviews/all"); all = got.reviews; total = all.length; } catch (error) {
      VB.failed(error);
      return VB.empty($("list"), "The reviews cannot be read right now.");
    }
    const names = new Map(all.map((r) => [r.port, r.name]));
    for (const [id, name] of [...names].sort((a, b) => a[1].localeCompare(b[1]))) $("port").append(new Option(name, id));
    for (const k in VB.ISSUES) $("issue").append(new Option(VB.ISSUES[k], k));
    $("port").value = new URLSearchParams(location.search).get("port") || "";
    draw();
    for (const id of ["q", "port", "os", "issue", "order"]) $(id).addEventListener(id === "q" ? "input" : "change", () => { state.shown = 20; draw(); });
    $("more").onclick = () => { state.shown += 30; draw(); };
    VB.every(async () => { all = (await get("/api/reviews/all")).reviews; total = all.length; draw(); });
  })();
})();
