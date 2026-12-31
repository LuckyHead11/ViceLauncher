/* Hardware: what people run the ports on, and what does well. */
"use strict";
(() => {
  const { $, el, n, one, get, link, plural } = VB;
  const state = { q: "", family: "" };
  let data = null, list = null;
  const maker = (name) => /nvidia|geforce|rtx|gtx|quadro/i.test(name) ? "NVIDIA" : /amd|radeon|ryzen/i.test(name) ? "AMD" : /intel|arc|iris|uhd/i.test(name) ? "Intel" : /^apple/i.test(name) ? "Apple" : "Other";
  const full = (short, long) => { const s = el("span", "", short); s.title = long; return s; };

  function cards() {
    const q = state.q.trim().toLowerCase();
    list.set(data.gpu.filter((g) => (!state.family || maker(g.name) === state.family) && (!q || (g.name + " " + VB.gpu(g.name)).toLowerCase().includes(q))));
  }
  function draw() {
    if (data.cards) data.gpu = data.cards;
    const top = data.gpu[0], hot = data.cpu[0];
    const cells = [
      [n(data.machines), "launchers counted", `${n(data.os.windows)} Windows, ${n(data.os.linux)} Linux, ${n(data.os.macos || 0)} Mac`],
      [VB.gpu(top?.name), "most common card", top ? plural(top.machines, "launcher") : ""],
      [VB.cpu(hot?.name), "most common processor", hot ? plural(hot.machines, "launcher") : ""],
      [n(VB.ram(data.median_ram)) + " GB", "usual memory", "half have less, half more"],
      [n(data.gpus), "different cards", n(data.cpus) + " different processors"],
    ];
    $("figures").replaceChildren(...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b))));

    list = VB.table($("cards"), { rows: [], sort: { key: "machines" }, limit: 15, empty: "No card matches that.", cols: [
      { key: "name", label: "Card", cell: (r) => { const a = link("pc.html#" + encodeURIComponent(VB.gpu(r.name).split(" / ")[0]), VB.gpu(r.name), "strong"); a.title = r.name; return a; } },
      { key: "machines", label: "Launchers", num: true },
      { key: "share", label: "Share", num: true, low: true, get: (r) => r.machines * 100 / data.machines, cell: (r, v) => n(v, 1) + "%" },
      { key: "ports", label: "Ports tried", num: true, low: true },
      { key: "fps", label: "Fps", num: true, about: "Average frame rate in reviews", cell: (r) => r.fps ? n(r.fps) : null },
      { key: "verdict", label: "Verdict", num: true, get: (r) => r.verdict || null, cell: (r) => VB.rating(r.verdict) },
    ] });
    cards();

    const sum = data.families.reduce((t, f) => t + f.machines, 0);
    VB.bars($("makers"), data.families.filter((f) => f.machines).map((f) => ({ label: f.name, value: f.machines, text: Math.round(f.machines * 100 / sum) + "%", title: `${f.name}: ${n(f.machines)} launchers` + (f.fps ? `, ${n(f.fps)} fps in reviews` : "") })));
    const groups = {};
    for (const g of data.gpu) { const s = VB.series(g.name); if (s) groups[s] = (groups[s] || 0) + g.machines; }
    VB.bars($("series"), Object.entries(groups).sort((a, b) => b[1] - a[1]).slice(0, 10).map(([k, v]) => ({ label: k, value: v })));
    const ram = {};
    for (const r of data.ram) { const s = VB.ram(r.name); if (s) ram[s] = (ram[s] || 0) + r.count; }
    VB.bars($("ram"), Object.entries(ram).map(([k, v]) => ({ size: +k, label: k + " GB", value: v })).sort((a, b) => a.size - b.size));
    VB.bars($("resolutions"), data.resolutions.slice(0, 8).map((r) => ({ label: String(r.name).replace("x", " × "), value: r.reviews, text: n(r.reviews) + (r.fps ? `, ${n(r.fps)} fps` : "") })));
    VB.bars($("distros"), (data.distros || []).slice(0, 10).map((d) => ({ label: d.name, value: d.machines })));

    VB.table($("cpus"), { rows: data.cpu, sort: { key: "machines" }, limit: 12, cols: [
      { key: "name", label: "Processor", cell: (r) => full(VB.cpu(r.name), r.name) },
      { key: "machines", label: "Launchers", num: true },
      { key: "fps", label: "Fps", num: true, cell: (r) => r.fps ? n(r.fps) : null },
      { key: "verdict", label: "Verdict", num: true, get: (r) => r.verdict || null, cell: (r) => r.verdict ? one(r.verdict) : null },
    ] });
    VB.table($("fastest"), { rows: data.fastest, sort: { key: "fps" }, limit: 12, cols: [
      { key: "gpu", label: "Machine", cell: (r) => { const s = full(VB.gpu(r.gpu), r.gpu); s.append(el("span", "sub", VB.cpu(r.cpu))); return s; } },
      { key: "reviews", label: "Reviews", num: true },
      { key: "fps", label: "Fps", num: true },
    ] });
    VB.table($("pairs"), { rows: data.pairs, sort: { key: "machines" }, limit: 10, cols: [
      { key: "gpu", label: "Card", cell: (r) => full(VB.gpu(r.gpu), r.gpu) },
      { key: "cpu", label: "Processor", cell: (r) => full(VB.cpu(r.cpu), r.cpu) },
      { key: "machines", label: "Launchers", num: true },
    ] });
    $("insights").replaceChildren(...(data.insights || []).map((t) => el("li", "", t)));
    if (!data.insights?.length) VB.empty($("insights"), "Not enough reviews yet.");
    VB.table($("ports"), { rows: data.ports, sort: { key: "machines" }, limit: 15, cols: [
      { key: "name", label: "Port", cell: (r) => link("port.html?id=" + encodeURIComponent(r.id), r.name, "strong") },
      { key: "machines", label: "Machines", num: true },
      { key: "gpu", label: "Most common card", low: true, cell: (r) => full(VB.gpu(r.gpu), r.gpu || "") },
      { key: "cpu", label: "Most common processor", low: true, cell: (r) => full(VB.cpu(r.cpu), r.cpu || "") },
      { key: "fps", label: "Fps", num: true, cell: (r) => r.fps ? n(r.fps) : null },
    ] });
  }
  function rates(all) {
    const got = {};
    for (const r of all.reviews) { const s = VB.series(r.gpu); if (s && r.fps > 1) (got[s] ||= []).push(r.fps); }
    VB.bars($("series-fps"), Object.entries(got).filter(([, v]) => v.length >= 5).map(([k, v]) => ({ label: k, value: v.reduce((a, b) => a + b, 0) / v.length, count: v.length }))
      .sort((a, b) => b.value - a.value).slice(0, 10).map((r) => ({ label: r.label, value: r.value, text: n(r.value) + " fps", title: `${r.label}: ${n(r.value, 1)} fps over ${r.count} reviews` })), { empty: "Not enough reviews yet." });
  }
  (async () => {
    try { data = await get("/api/hardware"); draw(); } catch (error) { VB.failed(error); return; }
    try { rates(await get("/api/reviews/all")); } catch { VB.empty($("series-fps"), "Not available right now."); }
  })();
  VB.every(async () => {
    const [fresh, all] = await Promise.all([get("/api/hardware"), get("/api/reviews/all")]);
    data = fresh;
    draw();
    rates(all);
  });
  $("find").addEventListener("input", (event) => { state.q = event.target.value; if (list) cards(); });
  VB.choice("family", (v) => { state.family = v; if (list) cards(); });
})();
