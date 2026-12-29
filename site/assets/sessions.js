/* Shared, measured runs. ?session= opens one, ?port= filters; both links are used by the launcher. */
"use strict";
(() => {
  const { $, el, n, one, get, link, span, plural } = VB;
  const query = new URLSearchParams(location.search);
  let all = [], list = null;

  const card = (s) => VB.gpu(String(s.machine || "").split(" · ")[0]);
  const chip = (s) => VB.cpu(String(s.machine || "").split(" · ")[1] || "");
  const shot = (s) => VB.API + "/api/session/" + encodeURIComponent(s.sid) + (s.shot_count ? "/shot/0" : "/shot");
  const weighted = (rows, key) => {
    let sum = 0, time = 0;
    for (const r of rows) if (r[key] > 0) { const w = r.measured || r.seconds || 1; sum += r[key] * w; time += w; }
    return time ? sum / time : null;
  };

  function draw() {
    const port = $("port").value, os = $("os").value, days = +$("when").value, q = $("q").value.trim().toLowerCase();
    const rows = all.filter((s) => (!port || s.port === port) && (!os || s.os === os) && (!days || s.started > Date.now() / 1000 - days * 86400) && (!q || String(s.machine).toLowerCase().includes(q)));
    const longest = Math.max(0, ...rows.map((r) => r.seconds));
    const cells = [
      [n(rows.length), rows.length === 1 ? "shared run" : "shared runs", plural(new Set(rows.map((r) => r.port)).size, "port")],
      [span(rows.reduce((t, r) => t + r.seconds, 0)), "played", "longest run " + span(longest)],
      [one(weighted(rows, "avg")), "average fps", "long runs count for more"],
      [one(weighted(rows, "low1")), "1% low", "the slowest moments"],
      [n(rows.filter((r) => r.os === "linux").length), "on Linux", `${n(rows.filter((r) => r.os === "windows").length)} on Windows, ${n(rows.filter((r) => r.os === "macos").length)} on Mac`],
    ];
    $("figures").replaceChildren(...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b))));
    list.set(rows);
    const groups = {};
    for (const r of rows) (groups[r.port] ||= []).push(r);
    VB.table($("ports"), { rows: Object.entries(groups).map(([id, g]) => ({ id, name: g[0].name, runs: g.length, avg: weighted(g, "avg"), low1: weighted(g, "low1"), time: g.reduce((t, r) => t + r.seconds, 0) })), sort: { key: "avg" }, limit: 10, empty: "No run matches.", cols: [
      { key: "name", label: "Port", cell: (r) => r.id === "custom" ? r.name : link("port.html?id=" + encodeURIComponent(r.id), r.name, "strong") },
      { key: "runs", label: "Runs", num: true },
      { key: "avg", label: "Average fps", num: true, cell: (r) => one(r.avg) },
      { key: "low1", label: "1% low", num: true, cell: (r) => one(r.low1) },
      { key: "time", label: "Played", num: true, low: true, cell: (r) => span(r.time) },
    ] });
    const pictures = rows.filter((r) => r.has_shot).slice(0, 8);
    if (!pictures.length) VB.empty($("shots"), "None of these runs came with a screenshot.");
    else $("shots").replaceChildren(...pictures.map((r) => {
      const img = el("img");
      img.loading = "lazy";
      img.alt = "Screenshot from " + r.name;
      img.src = shot(r);
      const a = link("?session=" + encodeURIComponent(r.sid), "", "");
      a.append(img, el("span", "", `${r.name}, ${card(r)}`));
      a.onclick = (event) => { event.preventDefault(); open(r.sid); };
      img.onerror = () => a.remove();
      return a;
    }));
  }

  async function open(sid) {
    const host = $("detail");
    host.hidden = false;
    host.replaceChildren(el("p", "note", "Reading the run…"));
    query.set("session", sid);
    history.replaceState(null, "", "?" + query);
    host.scrollIntoView({ block: "start" });
    let run;
    try { run = await get("/api/session/" + encodeURIComponent(sid)); } catch { return host.replaceChildren(el("p", "empty", "That run cannot be read. It may have been removed.")); }

    const others = el("select");
    others.append(new Option("Nothing", ""));
    for (const s of all.filter((x) => x.sid !== sid && x.avg)) others.append(new Option(`${s.name}, ${card(s)}, ${one(s.avg)} fps`, s.sid));
    const copy = el("button", "btn", "Copy link"), close = el("button", "btn", "Close");
    copy.onclick = async () => { try { await navigator.clipboard.writeText(location.href); copy.textContent = "Copied"; } catch { copy.textContent = "Copy it from the address bar"; } };
    close.onclick = () => { host.hidden = true; query.delete("session"); history.replaceState(null, "", query.size ? "?" + query : location.pathname); };
    host.replaceChildren(el("div", "head", el("div", "", el("h2", "", run.name + (run.build ? ", " + run.build : "")), el("p", "note", `${VB.osName(run.os)}, ${VB.stamp(run.started)}. ${run.machine || ""}`)), el("div", "tools", copy, close)));

    const mine = all.filter((s) => s.port === run.port && s.sid !== sid);
    const usual = weighted(mine, "avg");
    const cells = [
      [run.avg ? one(run.avg) : "–", "average fps", usual && run.avg ? (run.avg >= usual ? "+" : "") + one(run.avg - usual) + " against other runs" : ""],
      [run.median ? one(run.median) : "–", "median fps", "half the time above"],
      [run.low5 ? one(run.low5) : "–", "5% low", ""],
      [run.low1 ? one(run.low1) : "–", "1% low", "the slowest moments"],
      [span(run.seconds), "played", run.whole ? "all of it measured" : span(run.measured) + " measured"],
      [VB.size(run.peak_working_set), "most memory", run.peak_vram ? one(run.peak_vram) + " GB video memory" : ""],
    ];
    host.append(el("div", "figures", ...cells.map(([v, a, b]) => el("div", "", el("b", "", v), el("span", "", a), el("small", "", b)))));

    const chart = el("div"), pick = el("label", "field", "Compare with", others);
    host.append(el("div", "head", el("h3", "", "Frame rate through the run"), pick), chart);
    host.lastElementChild.previousElementSibling.style.marginTop = "28px";
    const line = async () => {
      let other = null;
      if (others.value) try { other = await get("/api/session/" + encodeURIComponent(others.value)); } catch { /* the first run still shows */ }
      const points = (r) => (r.samples || []).map((s) => [Number(s.t) || 0, Number(s.fps)]).filter((p) => p[1] >= 0);
      const a = points(run), b = other ? points(other) : [];
      const times = [...new Set([...a, ...b].map((p) => p[0]))].sort((x, y) => x - y);
      const on = (list) => { const map = new Map(list); return times.map((t) => map.has(t) ? map.get(t) : null); };
      const series = [{ name: `${run.name}, ${card(run)}`, colour: "#7B5CFF", values: on(a) }];
      if (other) series.push({ name: `${other.name}, ${card(other)}`, colour: "#F2508C", values: on(b) });
      VB.lines(chart, { times, series, seconds: true, height: 260, unit: " fps", digits: 1, zoom: !other, when: (t) => span(t) + " in", label: "Frame rate through the run", nothing: "No frame rate was measured" });
    };
    others.onchange = line;
    await line();

    const low = el("div", "two");
    low.style.marginTop = "36px";
    const bands = el("div"), facts = el("dl", "facts");
    if (run.bands?.length) VB.bars(bands, run.bands.map((b) => ({ label: b.label + " fps", value: b.percent || 0, text: n(b.percent, 1) + "%", title: `${b.label} fps for ${span(b.seconds)}` })));
    else VB.empty(bands, "Not measured.");
    const fact = (a, b) => b && facts.append(el("div", "", el("dt", "", a), el("dd", "", b)));
    fact("Card", card(run)); fact("Processor", chip(run)); fact("Frames drawn", run.frames ? n(run.frames) : "");
    fact("Memory in use at most", run.peak_ram ? n(run.peak_ram) + "%" : ""); fact("Processor in use", run.avg_cpu ? n(run.avg_cpu) + "%" : "");
    fact("Launcher", run.version);
    low.append(el("div", "", el("h3", "", "Time at each frame rate"), bands), el("div", "", el("h3", "", "The machine"), facts));
    bands.style.marginTop = "12px";
    host.append(low);
    if (run.shots?.length || run.shot_url) {
      const shots = run.shots?.length ? run.shots : [{ url: run.shot_url }];
      const box = el("div", "shots");
      box.style.marginTop = "24px";
      for (const s of shots) {
        const img = el("img");
        img.loading = "lazy";
        img.src = VB.API + s.url;
        img.alt = "Screenshot from this run";
        const a = link(VB.API + s.url, "");
        a.target = "_blank";
        a.rel = "noopener";
        a.append(img, el("span", "", s.at != null ? span(s.at) + " into the run" : ""));
        box.append(a);
      }
      host.append(box);
    }
    if (run.notes?.length) host.append(el("details", "ask", el("summary", "", "What the port reported"), el("pre", "log", run.notes.join("\n"))));
  }

  (async () => {
    list = VB.table($("list"), { rows: [], sort: { key: "started" }, limit: 15, empty: "No run matches. Take a filter away to see more.", click: (r) => open(r.sid), cols: [
      { key: "name", label: "Port", cell: (r) => { const a = link("?session=" + encodeURIComponent(r.sid), r.name, "strong"); a.onclick = (event) => { event.preventDefault(); open(r.sid); }; return el("span", "", a, el("span", "sub", r.build ? String(r.build).slice(0, 18) : "")); } },
      { key: "machine", label: "Machine", low: true, cell: (r) => el("span", "", card(r) || "–", el("span", "sub", [chip(r), VB.osName(r.os)].filter(Boolean).join(", "))) },
      { key: "avg", label: "Average fps", num: true, get: (r) => r.avg || null, cell: (r, v) => v ? el("b", "", one(v)) : null },
      { key: "low1", label: "1% low", num: true, get: (r) => r.low1 || null, cell: (r, v) => v ? one(v) : null },
      { key: "seconds", label: "Length", num: true, cell: (r) => span(r.seconds) },
      { key: "peak_vram", label: "Video memory", num: true, low: true, get: (r) => r.peak_vram || null, cell: (r, v) => v ? one(v) + " GB" : null },
      { key: "started", label: "When", num: true, cell: (r) => VB.ago(r.started) },
    ] });
    try { all = (await get("/api/sessions")).sessions; } catch (error) {
      VB.failed(error);
      return VB.empty($("list"), "The runs cannot be read right now.");
    }
    const names = new Map(all.map((s) => [s.port, s.name]));
    for (const [id, name] of [...names].sort((a, b) => a[1].localeCompare(b[1]))) $("port").append(new Option(name, id));
    if (names.has(query.get("port"))) $("port").value = query.get("port");
    draw();
    for (const id of ["port", "os", "when", "q"]) $(id).addEventListener("input", draw);
    if (query.get("session")) open(query.get("session"));
  })();
})();
