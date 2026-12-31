/* Every listed mod: who uses it, and where it works. */
"use strict";
(() => {
  const { $, el, n, get, link, plural } = VB;
  let all = [], list = null, got = null;
  /* PortWatch's testers, the maker, or three quarters of the players. */
  const runs = (b) => b.yes || b.maker || (b.said_n && b.said_yes * 4 >= b.said_n * 3);
  const onPort = (m, port) => m.builds.find((b) => b.id === port);

  function draw() {
    const words = $("q").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const port = $("port").value, kind = $("kind").value;
    const rows = all.filter((m) => (!kind || m.kind === kind) && (!port || onPort(m, port))
      && words.every((w) => `${m.name} ${m.about}`.toLowerCase().includes(w)))
      .map((m) => port ? { ...m, ...onPort(m, port), id: m.id, name: m.name } : m);
    $("count").textContent = plural(rows.length, "mod") + (port ? " for " + $("port").selectedOptions[0].text : "") + ".";
    list.set(rows);
  }
  function works(m) {
    const good = m.builds.filter(runs);
    if (!good.length) return null;
    const box = el("span", "", good[0].page ? link("port.html?id=" + encodeURIComponent(good[0].id), good[0].name) : good[0].name,
      good.length > 1 ? el("span", "sub", "and " + plural(good.length - 1, "more", "more")) : "");
    box.title = good.map((b) => b.name).join(", ");
    return box;
  }
  function charts() {
    all = got.mods;
    const ports = new Map(), kinds = new Map();
    for (const m of all) {
      kinds.set(m.kind, (kinds.get(m.kind) || 0) + 1);
      for (const b of m.builds) {
        const p = ports.get(b.id) || { ...b, mods: 0 };
        if (runs(b)) p.mods++;
        ports.set(b.id, p);
      }
    }
    const used = all.filter((m) => m.players).sort((a, b) => b.players - a.players);
    if (used.length) VB.bars($("players"), used.slice(0, 10).map((m) => ({ label: m.name, value: m.players, href: m.url, title: `${m.name}: ${plural(m.players, "player")}` })));
    else {
      VB.noData($("players"), 160, "No data yet");
      $("players-note").textContent = "Launchers up to 2.6.5 do not report mods, so this fills up with the next version.";
    }
    VB.bars($("ports"), [...ports.values()].filter((p) => p.mods).sort((a, b) => b.mods - a.mods).slice(0, 10)
      .map((p) => ({ label: p.name, value: p.mods, href: p.page ? "port.html?id=" + encodeURIComponent(p.id) : "" })));
    VB.bars($("kinds"), [...kinds].sort((a, b) => b[1] - a[1]).map(([k, v]) => ({ label: VB.modKind(k), value: v })));
    return { ports, kinds };
  }
  function start() {
    const { ports, kinds } = charts();
    for (const p of [...ports.values()].sort((a, b) => a.name.localeCompare(b.name))) $("port").append(new Option(p.name, p.id));
    for (const k of [...kinds.keys()].sort()) $("kind").append(new Option(VB.modKind(k), k));
    $("port").value = new URLSearchParams(location.search).get("port") || "";
    if ($("port").selectedIndex < 0) $("port").value = "";

    const cols = [
      { key: "name", label: "Mod", cell: (m) => el("span", "", m.url ? link(m.url, m.name, "strong") : el("span", "strong", m.name), el("span", "sub", m.about || VB.modKind(m.kind))) },
      { key: "players", label: "Players", num: true, about: "People who ran a port with it switched on in the last 30 days", get: (m) => got.players ? m.players : null, cell: (m) => got.players ? n(m.players) : null },
      { key: "n", label: "Tested", num: true, about: "Reports from PortWatch's testers, without the maker's own", cell: (m) => m.n ? n(m.n) : null },
      { key: "yes", label: "Works", num: true, about: "How many of those reports say it works", get: (m) => m.n ? m.yes / m.n : null, cell: (m) => m.n ? Math.round(m.yes * 100 / m.n) + "%" : null },
      { key: "said_yes", label: "Players say", num: true, about: "How many players said in the launcher that it works, in the last 90 days", get: (m) => m.said_n ? m.said_yes / m.said_n : null, cell: (m) => m.said_n ? `${n(m.said_yes)} / ${n(m.said_n)}` : null },
      { key: "builds", label: "Runs on", low: true, sort: false, cell: works },
      { key: "stars", label: "Stars", num: true, low: true, about: "Stars on GitHub" },
    ];
    list = VB.table($("list"), { cols, rows: [], sort: { key: got.by }, limit: 25, empty: "No mod matches. Take a filter away to see more." });
    draw();
    for (const id of ["q", "port", "kind"]) $(id).addEventListener(id === "q" ? "input" : "change", draw);
  }
  VB.every(async () => {
    const fresh = await get("/api/mods");
    if (!list || !fresh.mods.length) return;
    got = fresh;
    charts();
    draw();
  });
  get("/api/mods").then((first) => {
    got = first;
    if (got.mods.length) return start();
    $("count").textContent = "";
    for (const id of ["list", "players", "ports", "kinds"]) VB.empty($(id), "The mod list cannot be read right now.");
  }).catch((error) => {
    VB.failed(error);
    $("count").textContent = "";
    for (const id of ["list", "players", "ports", "kinds"]) VB.empty($(id), "Not available right now.");
  });
})();
