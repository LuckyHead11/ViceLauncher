/* The front page: the download, the last day, and every port in one list. */
"use strict";
(() => {
  const { $, el, n, one, big, span, date, day, has, get, link, rating, spark } = VB;
  const state = { gpu: "", q: "" };
  let rows = [], list = null;

  /* Everyone in a port adds a minute of play each minute, so 60 people make an hour. */
  const perMinute = (board) => n(has(board.playing) ? board.playing / 60 : null, 1);

  /* Four big numbers with their last two weeks, then the rest in three short lists. */
  function figures(board, stats, views) {
    const days = stats?.days || [], today = days[days.length - 1], before = days[days.length - 2];
    const releases = stats?.releases, seen = board.retention || {}, systems = board.systems || {};
    /* Today is left out of the small lines: a day that has just begun looks like a fall. */
    const past = (list, key) => (list || []).slice(-15, -1).map((d) => d[key]);
    const began = views?.days.find((d) => d.views > 0);
    const big4 = [
      ["Hours played", big(Math.round(board.played / 3600)), "that's over " + n(Math.floor(board.played / 3155760) / 10, 1) + " years!", past(days, "hours")],
      ["Launchers counted", n(board.installs), n(board.new_today) + " new today", past(days, "new")],
      ["Runs finished", n(board.runs?.count), today ? n(today.runs) + " today" : "", past(days, "runs")],
      ["Vice Board views", views ? n(views.total) : "–", views ? n(views.today) + " today" + (began ? ", counted since " + day(began.day) : "") : "", past(views?.days, "views")],
    ];
    $("figures").replaceChildren(...big4.map(([label, value, small, line]) => {
      const most = Math.max(0, ...line.filter(has));
      return el("div", "", el("span", "", label), el("b", "", value), el("small", "", small),
        most ? spark(line, 240, 44, `The last two weeks, at most ${n(most)} in a day`) : "");
    }));

    const open = (s) => n(s?.online) + " open right now";
    const lists = [
      ["Today", [
        ["Launchers opened", n(board.today), n(seen.active_yesterday) + " yesterday"],
        ["Opened for the first time", n(board.new_today), before ? n(before.new) + " yesterday" : ""],
        ["Hours played", today ? n(today.hours) : "–", before ? n(before.hours) + " yesterday" : ""],
        ["Hours played per minute", perMinute(board), "at the pace right now", "per-minute"],
      ]],
      ["All time", [
        ["Downloads", releases ? n(releases.total) : "–", "all versions, on GitHub"],
        ["Launcher releases", releases ? n(releases.list.length) : "–", releases ? "newest: " + releases.latest.version : ""],
        ["Reviews", n(board.reviews.total), "from people who played"],
        ["Average run", board.runs?.avg_seconds ? span(board.runs.avg_seconds) : "–", "over all ports"],
      ]],
      ["Systems", [
        ["Windows", n(systems.windows?.installs), open(systems.windows)],
        ["Linux", n(systems.linux?.installs), open(systems.linux)],
        ["Mac", n(systems.macos?.installs), open(systems.macos)],
        ["Steam Decks", n(board.deck?.total), open(board.deck)],
      ]],
    ];
    $("tally").replaceChildren(...lists.map(([title, rows]) => el("div", "", el("h2", "", title), el("dl", "", ...rows.map(([label, value, small, id]) => {
      const cell = el("b", "", value);
      if (id) cell.id = id;
      return el("div", "", el("dt", "", label), el("dd", "", el("small", "", small), cell));
    })))));
  }

  async function skyline() {
    const h = await get("/api/history?hours=24");
    const gone = VB.offline(h);
    const clean = (list) => list.map((v, i) => gone[i] ? null : v);
    const online = clean(h.online), playing = clean(h.playing);
    VB.lines($("skyline"), {
      times: h.at, height: 190, bare: true, sunset: true, legend: false, table: false,
      placeholders: h.placeholders || [],
      label: "Launchers open and people in a port over the last 24 hours",
      series: [{ name: "Launchers open", colour: "#A894FF", values: online }, { name: "In a port", colour: "#FF9DBF", values: playing }],
    });
    const top = Math.max(...online.filter(has));
    $("skyline-note").replaceChildren(VB.legend([
      { name: "Launchers open", colour: "#A894FF" }, { name: "In a port", colour: "#FF9DBF" }]));
    if (Number.isFinite(top)) $("skyline-note").firstChild.append(el("span", "", `Last 24 hours, highest ${n(top)}`));
  }

  function build(board, stats) {
    rows = board.ports.filter((p) => !p.gone || p.reviews || p.hours).map((p) => {
      const s = stats?.ports?.[p.id] || {};
      const now = s.week?.players, before = s.week_before?.players;
      return Object.assign({}, p, {
        week: now, hoursWeek: s.week?.hours, day: s.day, stay: s.stay,
        change: has(now) && before >= 10 ? Math.round((now - before) * 100 / before) : null,
        tested: p.watch?.testing || p.score ? p.score : null,
      });
    });
    const cols = [
      { key: "name", label: "Port", cell: (r) => {
        const name = link("port.html?id=" + encodeURIComponent(r.id), r.name, "strong");
        return el("span", "", name, el("span", "sub", [String(r.gpu || "").split("/").map((g) => g === "INTEL" ? "Intel" : g).join(", "), r.system === "macos" ? "Mac" : "", r.gone ? "taken down" : ""].filter(Boolean).join(" · ")));
      } },
      { key: "playing", label: "Playing now", num: true, cell: (r) => r.playing ? el("b", "", n(r.playing)) : "0" },
      { key: "day", label: "Last 24 h", num: true, low: true, sort: false, cell: (r) => spark(r.day, 88, 24, "Players in the last 24 hours, at most " + n(Math.max(0, ...(r.day || [0])))) },
      { key: "week", label: "Players, 7 days", num: true, about: "Different launchers that ran it in the last seven days" },
      { key: "change", label: "Change", num: true, low: true, about: "Against the seven days before", cell: (r) => has(r.change) ? el("span", r.change > 0 ? "up" : r.change < 0 ? "down" : "", r.change >= 1000 ? "×" + Math.round(r.change / 100 + 1) : (r.change > 0 ? "+" : "") + r.change + "%") : null },
      { key: "hours", label: "Hours", num: true, low: true, about: "All hours played in it", cell: (r) => n(r.hours) },
      { key: "stay", label: "Come back", num: true, low: true, about: "Of the people who ran it, how many ran it three times or more", cell: (r) => has(r.stay) ? r.stay + "%" : null },
      { key: "avg_fps", label: "Fps", num: true, about: "Average frame rate from reviews", cell: (r) => r.avg_fps ? n(r.avg_fps) : null },
      { key: "tested", label: "Progress", num: true, low: true, about: "How far the port has come, from PortWatch", cell: (r) => r.tested ? r.tested + "%" : null },
      { key: "verdict", label: "Verdict", num: true, about: "Average of the reviews of the last seven days, out of five", cell: (r) => rating(r.verdict, r.week_reviews) },
    ];
    list = VB.table($("ports"), { cols, rows: [], sort: { key: stats ? "week" : "playing" }, limit: 15, empty: "No port matches that." });
    show();
  }
  function show() {
    const q = state.q.trim().toLowerCase();
    list?.set(rows.filter((r) => (!state.gpu || String(r.gpu).toUpperCase().includes(state.gpu)) && (!q || r.name.toLowerCase().includes(q) || r.id.includes(q))));
  }

  function extras(stats, views) {
    VB.week($("week"), stats.week);
    const days = stats.days.slice(-21);
    VB.columns($("daily"), {
      label: "Launchers opened each day", labels: days.map((d) => day(d.day)), long: days.map((d) => day(d.day, true)),
      series: [{ name: "Been here before", colour: "#7B5CFF", values: days.map((d) => Math.max(0, d.active - d.new)) },
        { name: "First time", colour: "#F2508C", values: days.map((d) => Math.min(d.new, d.active)) }],
    });
    const moves = Object.entries(stats.ports).map(([id, p]) => ({ id, name: p.name, by: p.week.players - p.week_before.players, now: p.week.players }))
      .filter((p) => p.by > 0).sort((a, b) => b.by - a.by).slice(0, 7);
    VB.bars($("rising"), moves.map((m) => ({ label: m.name, value: m.by, text: "+" + n(m.by), href: "port.html?id=" + encodeURIComponent(m.id), title: `${m.name}: ${n(m.now)} players this week, ${n(m.by)} more than the week before` })),
      { empty: "No port gained players this week." });
    const r = stats.records;
    const facts = el("dl", "records");
    const fact = (label, value, small) => facts.append(el("div", "", el("dt", "", label), el("dd", "", el("b", "", value), el("small", "", small))));
    const best = (list, key) => (list || []).reduce((top, d) => d[key] > (top?.[key] || 0) ? d : top, null);
    const runs = best(stats.days, "runs"), seen = best(views?.days, "views");
    if (r.online) fact("Most launchers open", n(r.online.count), VB.stamp(r.online.at));
    if (r.playing) fact("Most people playing", n(r.playing.count), VB.stamp(r.playing.at));
    if (r.day) fact("Most launchers in a day", n(r.day.count), day(r.day.day, true));
    if (r.hours) fact("Most hours in a day", n(r.hours.count), day(r.hours.day, true));
    if (runs) fact("Most runs in a day", n(runs.runs), day(runs.day, true));
    if (seen) fact("Most Vice Board views in a day", n(seen.views), day(seen.day, true));
    $("records").replaceChildren(facts);
    VB.bars($("versions"), stats.versions.slice(0, 7).map((v) => ({ label: v.name, value: v.launchers })));
  }

  /* The right file for the system this page is open on, and only a guess when it says so. */
  function download(stats) {
    const latest = stats?.releases?.latest;
    if (!latest) return;
    const pick = VB.pickFile(latest.files);
    const file = pick.file;
    $("get-note").textContent = `Version ${latest.version}, ${date(Date.parse(latest.at) / 1000)}. ` + (file ? `${VB.size(file.bytes)}, free. ` : "Free. ") + `Downloaded ${n(stats.releases.total)} times so far.`;
    if (!file) return;
    $("get").href = file.url;
    $("get").textContent = "Download for " + pick.name;
  }

  (async () => {
    let board, stats = null;
    const seen = get("/api/views?days=180").catch(() => null);
    try { board = await get("/api/board"); } catch (error) { VB.failed(error); }
    if (board) {
      VB.put("now-online", n(board.online));
      VB.put("now-playing", n(board.playing));
      figures(board, null);
      build(board, null);
      $("latest").replaceChildren(...board.recent.slice(0, 8).map((r) => VB.review(r, true)));
      skyline().catch(() => VB.noData($("skyline"), 190));
    } else VB.noData($("skyline"), 190);
    try { stats = await get("/api/stats"); } catch (error) { console.warn(error.message); }
    const views = await seen;
    if (board && (stats || views)) figures(board, stats, views);
    if (board && stats) {
      build(board, stats);
    } else if (!board) {
      VB.empty($("ports"), "The list comes back when the board does.");
      VB.empty($("latest"), "The reviews come back when the board does.");
    }
    get("/api/mods").then((got) => VB.mods($("mods"), $("mods-note"), got))
      .catch(() => { VB.empty($("mods"), "Not available right now."); $("mods-note").textContent = ""; });
    if (stats) { extras(stats, views); download(stats); }
    else for (const id of ["week", "daily", "rising", "records", "versions"]) VB.empty($(id), "Not available right now.");
  })();

  $("find").addEventListener("input", (event) => { state.q = event.target.value; show(); });
  VB.choice("gpu", (v) => { state.gpu = v; show(); });

  /* Keep the live figures live while the page is looked at. */
  setInterval(async () => {
    if (document.hidden) return;
    try {
      const board = await get("/api/board", true);
      for (const id of ["now-online", "live-online"]) VB.put(id, n(board.online));
      for (const id of ["now-playing", "live-playing"]) VB.put(id, n(board.playing));
      VB.put("per-minute", perMinute(board));
      VB.put("live-at", "Read " + VB.clock(board.generated_at));
    } catch { /* the figures on the page stay as they are */ }
  }, 60000);
  VB.every(async () => {
    const [board, stats, got, views] = await Promise.all([get("/api/board"), get("/api/stats"), get("/api/mods"), get("/api/views?days=180")]);
    figures(board, stats, views);
    build(board, stats);
    $("latest").replaceChildren(...board.recent.slice(0, 8).map((r) => VB.review(r, true)));
    extras(stats, views);
    download(stats);
    VB.mods($("mods"), $("mods-note"), got);
    await skyline();
  });
})();
