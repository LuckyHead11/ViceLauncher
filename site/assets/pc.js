/* My PC: rank the ports by how they went for people with the same graphics card. */
"use strict";
(() => {
  const { $, el, n, one, get, link, plural } = VB;
  let reviews = [], hardware = null, board = null, now = "";

  const mean = (list) => list.length ? list.reduce((a, b) => a + b, 0) / list.length : null;
  const same = (a, b) => { const set = new Set(VB.models(a)); return VB.models(b).some((m) => set.has(m)); };

  function show(card) {
    now = card.trim();
    const known = now.length > 2;
    $("answer").hidden = !known;
    $("popular").hidden = known;
    if (!known) return;
    const os = $("os").value;
    const pool = reviews.filter((r) => r.gpu && (!os || r.os === os));
    const exact = pool.filter((r) => same(r.gpu, now));
    const line = VB.series(now);
    const near = line ? pool.filter((r) => !same(r.gpu, now) && VB.series(r.gpu) === line) : [];
    /* Ports change fast, so a verdict only counts the last seven days. */
    const week = (list) => list.filter((r) => r.at * 1000 > Date.now() - 7 * 86400000);
    const typical = mean(week(pool).map((r) => r.verdict)) || 3;
    const alive = new Map(board.ports.map((p) => [p.id, p]));

    const rows = [];
    for (const [id, port] of alive) {
      if (port.gone) continue;
      const mine = exact.filter((r) => r.port === id), like = near.filter((r) => r.port === id);
      if (!mine.length && !like.length) continue;
      /* The same card counts in full, its series for a third, and one typical review steadies it. */
      const own = week(mine), close = week(like), weight = own.length + close.length * 0.33 + 1;
      const score = weight > 1 ? (own.reduce((t, r) => t + r.verdict, 0) + close.reduce((t, r) => t + r.verdict, 0) * 0.33 + typical) / weight : null;
      const rate = (list) => mean(list.filter((r) => r.fps > 1).map((r) => r.fps));
      rows.push({ id, name: port.name, score, mine: mine.length, like: like.length, fps: rate(mine) ?? rate(like), own: rate(mine) !== null, playing: port.playing });
    }
    const machines = (hardware?.cards || hardware?.gpu || []).filter((g) => same(g.name, now));
    const count = machines.reduce((t, g) => t + g.machines, 0);
    const best = rows.filter((r) => r.score).sort((a, b) => b.score - a.score)[0];
    const fps = mean(exact.filter((r) => r.fps > 1).map((r) => r.fps));
    const cells = [
      [best ? best.name : "–", "best bet", best ? "likely " + one(best.score) + " of 5" : "no review with it this week"],
      [n(exact.length), exact.length === 1 ? "review from this card" : "reviews from this card", line ? n(near.length) + " more from the " + line + " series" : ""],
      [fps ? n(fps) : "–", "average fps", fps ? "in any port" : "no frame rate given yet"],
      [n(count), "launchers with it", hardware ? "of " + n(hardware.machines) : ""],
    ];
    $("figures").replaceChildren(...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b))));
    $("rank-note").textContent = rows.length ? "Reviews from the same card count most. Fewer reviews means a less certain answer." : "";
    VB.table($("rank"), { rows, sort: { key: "score" }, limit: 12, empty: "No review from this card or its series yet. Try the name without “Ti” or “XT”, or see the ports page for all cards.", cols: [
      { key: "name", label: "Port", cell: (r) => link("port.html?id=" + encodeURIComponent(r.id), r.name, "strong") },
      { key: "score", label: "Likely verdict", num: true, cell: (r) => VB.rating(r.score) },
      { key: "fps", label: "Fps", num: true, cell: (r) => r.fps ? el("span", "", n(r.fps), r.own ? "" : el("span", "sub", "same series")) : null },
      { key: "mine", label: "This card", num: true, about: "Reviews from this card" },
      { key: "like", label: "Same series", num: true, low: true, about: "Reviews from cards of the same series" },
      { key: "playing", label: "Playing now", num: true, low: true },
    ] });
    $("same-note").textContent = exact.length ? plural(exact.length, "review") + ", newest first." : "";
    if (exact.length) $("same").replaceChildren(...exact.slice(0, 8).map((r) => VB.review(r, true)));
    else VB.empty($("same"), "None yet. After a run, the launcher lets you leave the first one.");
    const pairs = (hardware?.pairs || []).filter((p) => same(p.gpu, now)).slice(0, 8);
    VB.bars($("like"), pairs.map((p) => ({ label: VB.cpu(p.cpu), value: p.machines, title: `${p.cpu}: ${p.machines} launchers` })), { empty: "Not enough of them to say which processors they have." });
    history.replaceState(null, "", "#" + encodeURIComponent(now));
  }

  /* Read in the page and used in the page: the name of the card goes nowhere. */
  function detect() {
    const gl = document.createElement("canvas").getContext("webgl");
    const info = gl?.getExtension("WEBGL_debug_renderer_info");
    const raw = gl ? String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER)) : "";
    const hit = raw.match(/(?:GeForce\s+)?((?:RTX|GTX)\s*\d{3,4}(?:\s*(?:Ti|SUPER))*(?:\s*Laptop GPU)?)|((?:Radeon\s+)?RX\s*\d{4}\s*(?:XTX|XT|GRE|M|S)?)|(Arc(?:\(TM\))?\s*[AB]\d{3})|(Apple M\d+(?: (?:Pro|Max|Ultra))?)/i);
    const name = hit ? VB.gpu(hit[0]).replace(/^Radeon\s+/i, "").trim() : "";
    $("detect-note").textContent = name ? "Your browser says: " + name + ". It stayed on this page." : "Your browser would not say which card it is. Type its name above.";
    if (name) { $("card").value = name; show(name); }
  }

  const read = async () => {
    [board, hardware, reviews] = await Promise.all([get("/api/board"), get("/api/hardware").catch(() => hardware), get("/api/reviews/all").then((r) => r.reviews)]);
  };
  function common() {
    const names = new Map();
    for (const g of hardware?.cards || hardware?.gpu || []) if (VB.series(g.name) && !g.name.includes("/")) names.set(VB.gpu(g.name), (names.get(VB.gpu(g.name)) || 0) + g.machines);
    const ranked = [...names].sort((a, b) => b[1] - a[1]);
    $("card-list").replaceChildren(...ranked.map(([name]) => { const o = el("option"); o.value = name; return o; }));
    VB.bars($("common"), ranked.slice(0, 14).map(([name, count]) => ({ label: name, value: count, href: "#" + encodeURIComponent(name) })));
  }
  (async () => {
    try { await read(); } catch (error) { VB.failed(error); return; }
    common();
    const asked = () => { const card = decodeURIComponent(location.hash.slice(1)); $("card").value = card; show(card); };
    window.addEventListener("hashchange", asked);
    if ($("card").value) show($("card").value); else asked();
    let wait;
    $("card").addEventListener("input", () => { clearTimeout(wait); wait = setTimeout(() => show($("card").value), 250); });
    $("os").addEventListener("change", () => show(now));
    $("detect").onclick = detect;
    VB.every(async () => { await read(); common(); if (now) show(now); });
  })();
})();
