/* Up to four ports side by side. The choice lives in the address, after the #. */
"use strict";
(() => {
  const { $, el, n, one, has, get, link } = VB;
  let board = null, stats = null, week = null, chosen = [], group = null;

  function selects() {
    const names = board.ports.slice().sort((a, b) => a.name.localeCompare(b.name));
    $("pick").replaceChildren();
    for (let i = 0; i < 4; i++) {
      const box = el("select");
      box.setAttribute("aria-label", "Port " + (i + 1));
      box.append(new Option(i < 2 ? "Choose a port" : "Add a port", ""));
      for (const p of names) box.append(new Option(p.name, p.id));
      box.value = chosen[i] || "";
      box.onchange = () => {
        const all = [...$("pick").querySelectorAll("select")].map((s) => s.value);
        chosen = all.filter((v, k) => v && all.indexOf(v) === k);
        history.replaceState(null, "", "#" + chosen.map(encodeURIComponent).join(","));
        draw();
      };
      $("pick").append(box);
    }
  }

  /* `again` is the same ports with newer figures: the choice and the zoom stay. */
  function draw(again) {
    if (again !== true) { selects(); group = { charts: [], from: 0, to: 0 }; }
    const ports = chosen.map((id) => board.ports.find((p) => p.id === id)).filter(Boolean);
    if (!ports.length) {
      VB.empty($("table"), "Choose a port above to begin.");
      $("lines").replaceChildren();
      $("spreads").replaceChildren();
      return;
    }
    const of = (p) => stats?.ports?.[p.id] || {};
    /* 1: more is better, -1: less is better, 0: just a fact. */
    const lines = [
      ["Verdict, last seven days", 1, (p) => p.verdict, (v) => one(v) + " of 5"],
      ["Reviews", 0, (p) => p.reviews, n],
      ["Fps in reviews", 1, (p) => p.avg_fps || null, (v) => n(v, 1)],
      ["Progress, from PortWatch", 1, (p) => p.score || null, (v) => v + "%"],
      ["Picture, from PortWatch", 1, (p) => p.watch?.picture, (v) => v + "%"],
      ["Video memory needed", -1, (p) => p.watch?.vram_gb, (v) => n(v, 1) + " GB"],
      ["Memory needed", -1, (p) => p.watch?.ram_gb, (v) => n(v, 1) + " GB"],
      ["Playing now", 1, (p) => p.playing, n],
      ["Players, 7 days", 1, (p) => of(p).week?.players, n],
      ["Hours played", 1, (p) => p.hours, n],
      ["Come back three times or more", 1, (p) => of(p).stay, (v) => v + "%"],
      ["Average run", 1, (p) => p.avg_session || null, (v) => n(v) + " min"],
      ["Reviews that got to missions", 1, (p) => { const t = Object.values(p.stages || {}).reduce((a, b) => a + b, 0); return t >= 3 ? Math.round((p.stages.mission || 0) * 100 / t) : null; }, (v) => v + "%"],
      ["Reviews that name crashes", -1, (p) => p.reviews >= 3 ? Math.round((p.issues?.crash || 0) * 100 / p.reviews) : null, (v) => v + "%"],
      ["Graphics cards", 0, (p) => String(p.gpu || "").split("/").map((g) => g === "INTEL" ? "Intel" : g).join(", ") || null, (v) => v],
    ];
    const top = el("tr", "", el("th", "", ""), ...ports.map((p) => el("th", "num", link("port.html?id=" + encodeURIComponent(p.id), p.name, "strong"))));
    const body = el("tbody");
    for (const [label, better, read, write] of lines) {
      const values = ports.map(read);
      const known = values.filter(has);
      if (!known.length) continue;
      const best = better && known.length > 1 && new Set(known).size > 1 ? (better > 0 ? Math.max(...known) : Math.min(...known)) : null;
      body.append(el("tr", "", el("td", "", label), ...values.map((v) => {
        const cell = el("td", "num", has(v) ? write(v) : "–");
        if (best !== null && v === best) { cell.classList.add("best"); cell.append(el("span", "best-word", "best")); }
        return cell;
      })));
    }
    $("table").replaceChildren(el("div", "table-wrap", el("table", "data", el("thead", "", top), body)));

    if (week) {
      const gone = VB.offline(week);
      VB.lines($("lines"), { times: week.at, group, height: 260, zoom: true, placeholders: week.placeholders || [], label: "People playing each port over seven days", series: ports.map((p, i) => {
        const row = week.ports.find((w) => w.id === p.id);
        return { name: p.name, colour: VB.COLOURS[i], values: week.at.map((_, k) => gone[k] ? null : row?.playing[k] ?? null) };
      }) });
    }
    $("spreads").replaceChildren(...ports.map((p) => {
      const host = el("div"), inner = el("div");
      host.append(el("h3", "", p.name), inner);
      inner.style.marginTop = "10px";
      get("/api/port?id=" + encodeURIComponent(p.id)).then((d) => VB.spread(inner, d.verdict)).catch(() => VB.empty(inner, "Not available right now."));
      return host;
    }));
  }

  (async () => {
    try { board = await get("/api/board"); } catch (error) { VB.failed(error); return; }
    [stats, week] = await Promise.all([get("/api/stats").catch(() => null), get("/api/history?hours=168").catch(() => null)]);
    const read = () => location.hash.slice(1).split(",").map(decodeURIComponent).filter((id) => board.ports.some((p) => p.id === id)).slice(0, 4);
    chosen = read();
    const busy = board.ports.filter((p) => !p.gone).sort((a, b) => (stats?.ports?.[b.id]?.week.players || b.playing) - (stats?.ports?.[a.id]?.week.players || a.playing)).map((p) => p.id);
    while (chosen.length < 2 && busy.length) { const next = busy.shift(); if (!chosen.includes(next)) chosen.push(next); }
    window.addEventListener("hashchange", () => { chosen = read(); draw(); });
    draw();
  })();
  VB.every(async () => {
    if (!week || !group) return;
    const got = await Promise.all([get("/api/board"), get("/api/stats"), get("/api/history?hours=168")]);
    VB.follow(group, week.at, got[2].at);
    [board, stats, week] = got;
    draw(true);
  });
})();
