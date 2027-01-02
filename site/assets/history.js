/* Activity over time. Every line chart on the page shares one stretch of time. */
"use strict";
(() => {
  const { $, el, n, has, get, day } = VB;
  const group = { charts: [], from: 0, to: 0 };
  let data = null, gone = [], stats = null, chosen = [], measure = "people", preset = "168";

  /* Filled once the releases are known: 2.4 and 3.0, not 2.4.1. */
  const marks = [];
  const bigReleases = (list) => list.map((r) => ({ at: Date.parse(r.at) / 1000, label: (/^(\d+\.\d+)(\.0)?$/.exec(r.version) || [])[1] }))
    .filter((r) => r.label && r.at).sort((a, b) => a.at - b.at);

  const clean = (values) => values.map((v, i) => gone[i] ? null : v);

  function figures() {
    const inside = data.at.map((t, i) => t >= group.from && t <= group.to && !gone[i] && has(data.online[i]) && has(data.playing[i]));
    const pick = (values) => values.filter((_, i) => inside[i]);
    const online = pick(data.online), playing = pick(data.playing);
    const mean = (list) => list.length ? list.reduce((a, b) => a + b, 0) / list.length : null;
    const top = Math.max(...online), best = Math.max(...playing);
    const at = (values, v) => VB.stamp(data.at[values.findIndex((x, i) => inside[i] && x === v)]);
    const cells = online.length ? [
      [n(top), "most launchers open", at(data.online, top)],
      [n(best), "most people playing", at(data.playing, best)],
      [n(mean(online)), "open on average", ""],
      [n(mean(playing)), "playing on average", n(mean(playing) * 100 / (mean(online) || 1)) + "% of open launchers"],
      [n(playing.reduce((a, b) => a + b, 0) * data.step / 3600), "hours played", "from the points shown"],
    ] : [];
    $("figures").replaceChildren(...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b))));
    $("range-note").textContent = `${VB.stamp(group.from)} to ${VB.stamp(group.to)}. Drag across a chart to zoom in. Every chart follows.`;
    const rows = data.ports.map((p) => {
      const values = p.playing.filter((_, i) => inside[i]);
      const step = Math.max(1, Math.floor(values.length / 60)), small = [];
      for (let i = 0; i < values.length; i += step) small.push(Math.max(...values.slice(i, i + step)));
      return { id: p.id, name: p.name, own: p.custom, most: Math.max(0, ...values), mean: mean(values) || 0, some: values.length ? values.filter((v) => v > 0).length * 100 / values.length : 0, now: p.playing[p.playing.length - 1], small };
    }).filter((r) => r.most > 0);
    each.set(rows);
  }

  let each = null;
  function setup() {
    each = VB.table($("each"), { rows: [], sort: { key: "mean" }, limit: 20, empty: "Nobody was in a port then.", cols: [
      { key: "name", label: "Port", cell: (r) => r.own ? r.name : VB.link("port.html?id=" + encodeURIComponent(r.id), r.name, "strong") },
      { key: "small", label: innerWidth < 700 ? "Trend" : "Over the time shown", sort: false, num: true, cell: (r) => VB.spark(r.small, innerWidth < 700 ? 70 : 260, 28, `At most ${r.most} playing`) },
      { key: "now", label: "Now", num: true, low: true },
      { key: "most", label: "Most at once", num: true },
      { key: "mean", label: "Average", num: true, cell: (r) => n(r.mean, 1) },
      { key: "some", label: "Someone in it", num: true, low: true, about: "Share of the time with at least one person in the port", cell: (r) => n(r.some) + "%" },
    ] });
  }

  function portLines() {
    const host = $("ports-line");
    group.charts = group.charts.filter((c) => c !== portLines.draw);
    const before = group.charts.length;
    VB.lines(host, { times: data.at, group, marks, placeholders: data.placeholders || [], zoom: true, height: 300, label: "People playing in each chosen port",
      series: chosen.map((id, i) => ({ id, i })).filter((c) => data.ports.some((p) => p.id === c.id)).map(({ id, i }) => { const p = data.ports.find((x) => x.id === id); return { name: p.name, colour: VB.COLOURS[i], values: clean(p.playing) }; }) });
    portLines.draw = group.charts[before];
  }
  function picker() {
    const box = $("pick");
    box.replaceChildren();
    const names = data.ports.slice().sort((a, b) => a.name.localeCompare(b.name));
    for (let i = 0; i < 5; i++) {
      const s = el("select");
      s.setAttribute("aria-label", "Port " + (i + 1));
      s.style.maxWidth = "150px";
      s.append(new Option("None", ""));
      for (const p of names) s.append(new Option(p.name, p.id));
      s.value = chosen[i] || "";
      s.onchange = () => { chosen[i] = s.value; portLines(); };
      box.append(s);
    }
  }

  function daily() {
    const rows = stats.days.filter((d) => measure === "people" || has(d.hours));
    const base = { label: "Each day", labels: rows.map((d) => day(d.day)), long: rows.map((d) => day(d.day, true)), height: 230 };
    const series = measure === "people"
      ? [{ name: "Been here before", colour: "#7B5CFF", values: rows.map((d) => Math.max(0, d.active - d.new)) }, { name: "First time", colour: "#F2508C", values: rows.map((d) => Math.min(d.new, d.active)) }]
      : [{ name: measure === "hours" ? "Hours played" : "Finished runs", colour: "#7B5CFF", values: rows.map((d) => d[measure]) }];
    VB.columns($("daily"), Object.assign(base, { series }));
  }

  /* Counted since 3.0.3 came out, so this chart begins there and not with the others. */
  function versionLines() {
    const list = data.versions || [], first = Math.min(...list.map((v) => v.online.findIndex(has)));
    if (!list.length || data.at.length - first < 2) return VB.empty($("versions-line"), "The line starts here once the first half hour is counted.");
    $("versions-note").textContent = `Which version the open launchers run, since ${VB.stamp(data.at[first])}.`;
    VB.lines($("versions-line"), { times: data.at.slice(first), marks, placeholders: (data.placeholders || []).filter((gap) => gap.at >= data.at[first]), height: 220, label: "Open launchers by version",
      series: list.slice(0, 5).map((v, i) => ({ name: v.name, colour: VB.COLOURS[i], values: v.online.slice(first) })) });
  }
  function versionTable() {
    const total = stats.versions.reduce((sum, v) => sum + v.launchers, 0);
    VB.table($("versions"), { sort: { key: "launchers" }, limit: 8, empty: "No launcher was seen this week.",
      rows: stats.versions.map((v) => {
        const line = (data.versions || []).find((x) => x.name === v.name);
        return { name: v.name, launchers: v.launchers, share: v.launchers * 100 / total, now: line ? line.online[line.online.length - 1] : null };
      }),
      cols: [
        { key: "name", label: "Version" },
        { key: "now", label: "Open now", num: true, cell: (r) => has(r.now) ? n(r.now) : "\u2013" },
        { key: "launchers", label: "Seen this week", num: true },
        { key: "share", label: "Share", num: true, cell: (r) => n(r.share, 1) + "%" },
      ] });
  }

  function range(value) {
    preset = value;
    const last = data.at[data.at.length - 1];
    const from = value === "all" ? data.at[0] : Math.max(data.at[0], last - value * 3600);
    $("reset").hidden = true;
    group.quiet = true;
    VB.zoom(group, from, last);
    group.quiet = false;
  }

  function take(got) {
    data = got;
    gone = VB.offline(data);
    /* The first days had one or two launchers and mostly blanks: begin where the board really does. */
    const begin = Math.max(0, data.online.findIndex((v, i) => v > 0 && data.online.slice(i, i + 8).every((x) => x > 0)));
    for (const key of ["at", "online", "playing", "windows", "linux", "macos"]) data[key] = (data[key] || []).slice(begin);
    for (const p of data.ports) p.playing = p.playing.slice(begin);
    for (const v of data.versions || []) v.online = v.online.slice(begin);
    gone = gone.slice(begin);
  }
  function mainLines() {
    const placeholders = data.placeholders || [];
    VB.lines($("main-line"), { times: data.at, group, marks, placeholders, zoom: true, height: 300, label: "Launchers open and people playing",
      series: [{ name: "Launchers open", colour: "#7B5CFF", values: clean(data.online) }, { name: "In a port", colour: "#F2508C", values: clean(data.playing) }] });
    VB.lines($("os-line"), { times: data.at, group, marks, placeholders, zoom: true, height: 200, label: "Launchers open on Windows, Linux and Mac",
      series: [{ name: "Windows", colour: "#5B8DEF", values: clean(data.windows) }, { name: "Linux", colour: "#C08A2E", values: clean(data.linux) }, { name: "Mac", colour: "#2FA89A", values: clean(data.macos) }] });
  }
  function fromStats(got) {
    stats = got;
    marks.splice(0, marks.length, ...bigReleases(stats.releases?.list || []));
    for (const draw of group.charts) draw();
    versionLines();
    versionTable();
    daily();
    VB.week($("week"), stats.week);
  }

  async function first() {
    try { take(await get("/api/history?full=1")); } catch (error) {
      VB.failed(error);
      for (const id of ["main-line", "os-line", "ports-line"]) VB.noData($(id), 200);
      return;
    }
    const last = data.at[data.at.length - 1];
    group.from = Math.max(data.at[0], last - 168 * 3600);
    group.to = last;
    chosen = data.ports.filter((p) => !p.custom).map((p) => ({ id: p.id, sum: p.playing.slice(-168 * 3600 / data.step).reduce((a, b) => a + (b || 0), 0) })).sort((a, b) => b.sum - a.sum).slice(0, 4).map((p) => p.id);
    setup();
    mainLines();
    versionLines();
    picker();
    portLines();
    group.changed = () => { $("reset").hidden = !!group.quiet; figures(); };
    figures();
    try { fromStats(await get("/api/stats")); } catch { VB.empty($("versions"), "Not available right now."); VB.empty($("daily"), "Not available right now."); VB.empty($("week"), "Not available right now."); }
  }
  first();
  VB.every(async () => {
    if (!data) return first();
    const [points, days] = await Promise.all([get("/api/history?full=1"), get("/api/stats")]);
    const before = data.at;
    take(points);
    VB.follow(group, before, data.at);
    mainLines();
    portLines();
    figures();
    fromStats(days);
  });
  VB.choice("range", (v) => { if (data) range(v); });
  VB.choice("measure", (v) => { measure = v; if (stats) daily(); });
  $("reset").onclick = () => range(preset);
})();
