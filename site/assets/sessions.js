/* Sessions: shared runs, port by port and one at a time. */

const API_PARAM = new URLSearchParams(location.search).get("api");
const API = API_PARAM === "local" ? "" : (API_PARAM || "https://vice.kirbybirdies.com");
const SYSTEM_LABEL = { windows: "Windows", linux: "Linux" };
const PAGE = 12;
const PARAMS = new URLSearchParams(location.search);

const STATE = {
  sessions: [],
  ports: [],
  total: 0,
  played: 0,
  systems: { windows: 0, linux: 0 },
  filter: {
    port: PARAMS.get("port") || "",
    os: PARAMS.get("os") || "",
    range: PARAMS.get("range") || "",
    sort: PARAMS.get("sort") || "new",
  },
  shown: PAGE,
  detail: null,
};

const SORTS = {
  new: (a, b) => (b.started || 0) - (a.started || 0),
  avg: (a, b) => (b.avg || 0) - (a.avg || 0) || (b.started || 0) - (a.started || 0),
  low: (a, b) => (b.low1 || 0) - (a.low1 || 0) || (b.started || 0) - (a.started || 0),
  long: (a, b) => (b.seconds || 0) - (a.seconds || 0) || (b.started || 0) - (a.started || 0),
};

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

function num(value, digits = 1) {
  return Number.isFinite(value) ? value.toFixed(digits) : "—";
}

function bytes(value) {
  if (!value) return "—";
  const gb = value / (1 << 30);
  if (gb >= 1) return gb.toFixed(1) + " GB";
  return Math.round(value / (1 << 20)) + " MB";
}

function duration(seconds) {
  const secs = Math.max(0, Number(seconds) || 0);
  if (secs >= 3600) {
    return Math.floor(secs / 3600) + " h " + String(Math.floor((secs % 3600) / 60)).padStart(2, "0") + " min";
  }
  if (secs >= 60) return Math.floor(secs / 60) + " min " + String(Math.floor(secs % 60)).padStart(2, "0") + " s";
  return Math.round(secs) + " s";
}

function when(epoch) {
  if (!epoch) return "—";
  return new Date(epoch * 1000).toLocaleString(undefined,
    { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

function whenDay(epoch) {
  if (!epoch) return "—";
  return new Date(epoch * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" });
}

function system(session) {
  return session.os === "linux" ? "linux" : "windows";
}

function osChip(os) {
  const key = os === "linux" ? "linux" : "windows";
  const chip = el("span", "os-chip " + key);
  chip.append(el("i"), document.createTextNode(SYSTEM_LABEL[key]));
  return chip;
}

function systemsLine(systems) {
  if (!systems) return "—";
  const win = systems.windows || 0;
  const lin = systems.linux || 0;
  if (!win && !lin) return "—";
  return win + " Windows · " + lin + " Linux";
}

async function get(path) {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), 12000);
  try {
    const res = await fetch(API + path, { signal: stop.signal, mode: "cors" });
    if (!res.ok) throw new Error("HTTP " + res.status);
    return await res.json();
  } finally {
    clearTimeout(timer);
  }
}

function syncUrl() {
  const url = new URL(location.href);
  for (const key of ["port", "os", "range", "sort"]) {
    const value = STATE.filter[key];
    if (value && !(key === "sort" && value === "new")) url.searchParams.set(key, value);
    else url.searchParams.delete(key);
  }
  history.replaceState(null, "", url);
}

/* ---------------------------------------------------------------- filtering */

function inRange(session) {
  if (!STATE.filter.range) return true;
  const days = Number(STATE.filter.range);
  return (session.started || 0) * 1000 >= Date.now() - days * 86400000;
}

function visibleSessions() {
  return STATE.sessions
    .filter((s) => (!STATE.filter.port || s.port === STATE.filter.port)
      && (!STATE.filter.os || system(s) === STATE.filter.os)
      && inRange(s))
    .sort(SORTS[STATE.filter.sort] || SORTS.new);
}

function filtered() {
  return Boolean(STATE.filter.port || STATE.filter.os || STATE.filter.range);
}

function weighted(rows, key, weightKey = "measured") {
  let total = 0;
  let weight = 0;
  for (const row of rows) {
    const value = Number(row[key]);
    const w = Number(row[weightKey] ?? row.seconds) || 0;
    if (!Number.isFinite(value) || value <= 0 || w <= 0) continue;
    total += value * w;
    weight += w;
  }
  return weight > 0 ? total / weight : null;
}

function portRows() {
  if (!filtered()) {
    return STATE.ports
      .filter((p) => !STATE.filter.port || p.port === STATE.filter.port)
      .slice();
  }
  const groups = new Map();
  for (const session of visibleSessions()) {
    let row = groups.get(session.port);
    if (!row) {
      const known = STATE.ports.find((p) => p.port === session.port);
      row = { port: session.port, name: session.name, gpu: known?.gpu || session.gpu || "",
        runs: 0, played: 0, systems: { windows: 0, linux: 0 }, last_started: 0,
        _fps: [], _low: [] };
      groups.set(session.port, row);
    }
    row.runs += 1;
    row.played += session.seconds || 0;
    row.systems[system(session)] += 1;
    row.last_started = Math.max(row.last_started, session.started || 0);
    row._fps.push(session);
    row._low.push(session);
  }
  return [...groups.values()].map((row) => ({
    ...row,
    avg: weighted(row._fps, "avg"),
    low1: weighted(row._low, "low1"),
  }));
}

/* ------------------------------------------------------------------ summary */

function renderSummary(rows) {
  const runs = filtered() ? rows.length : STATE.total;
  const played = filtered() ? rows.reduce((sum, s) => sum + (s.seconds || 0), 0) : STATE.played;
  const withFrames = rows.filter((s) => s.avg > 0);
  const avg = weighted(withFrames, "avg");
  const low = weighted(withFrames, "low1");
  const systems = filtered()
    ? rows.reduce((all, s) => { all[system(s)] += 1; return all; }, { windows: 0, linux: 0 })
    : STATE.systems;
  const win = systems.windows || 0;
  const lin = systems.linux || 0;
  const total = win + lin;

  document.getElementById("sum-runs").textContent = runs.toLocaleString();
  const ports = new Set(rows.map((s) => s.port)).size;
  document.getElementById("sum-ports").textContent =
    "across " + ports + (ports === 1 ? " port" : " ports");
  document.getElementById("sum-played").textContent = played ? duration(played) : "—";
  document.getElementById("sum-played-note").textContent =
    runs ? "average run " + duration(played / runs) : "nothing shared yet";
  document.getElementById("sum-fps").textContent = avg ? num(avg) : "—";
  document.getElementById("sum-fps-note").textContent = withFrames.length
    ? "from " + withFrames.length + (withFrames.length === 1 ? " run" : " runs") + " with frame data"
    : "no frame data yet";
  document.getElementById("sum-low").textContent = low ? num(low) : "—";
  document.getElementById("sum-low-note").textContent = low
    ? "slowest frames, averaged"
    : "no frame data yet";

  document.getElementById("sum-systems").textContent = total ? Math.round((win * 100) / total) + "% Windows" : "—";
  document.getElementById("sum-system-note").textContent = total ? systemsLine(systems) : "no shared runs yet";
  const split = document.getElementById("sum-split");
  split.children[0].style.width = total ? (win * 100) / total + "%" : "0";
  split.children[1].style.width = total ? (lin * 100) / total + "%" : "0";
}

/* --------------------------------------------------------------------- ports */

function sparkline(values) {
  const clean = values.filter((v) => Number.isFinite(v) && v > 0);
  if (clean.length < 2) return null;
  const top = Math.max(...clean);
  const bottom = Math.min(...clean);
  const span = Math.max(1, top - bottom);
  const width = 92;
  const height = 22;
  const points = clean.map((v, i) => {
    const x = clean.length === 1 ? width / 2 : (i * width) / (clean.length - 1);
    const y = height - 2 - ((v - bottom) / span) * (height - 5);
    return x.toFixed(1) + "," + y.toFixed(1);
  }).join(" ");
  const svg = el("span", "pr-spark");
  svg.innerHTML = '<svg viewBox="0 0 92 22" width="92" height="22" aria-hidden="true">'
    + '<polyline points="' + points + '" fill="none" stroke="currentColor" stroke-width="1.6" '
    + 'stroke-linecap="round" stroke-linejoin="round"/></svg>';
  svg.title = "Last " + clean.length + " runs: " + clean.map((v) => v.toFixed(1)).join(" → ");
  return svg;
}

function renderPorts() {
  const host = document.getElementById("port-grid");
  host.replaceChildren();
  const rows = portRows().sort((a, b) => ((b.avg || 0) - (a.avg || 0)) || a.name.localeCompare(b.name));
  document.getElementById("port-note").textContent = rows.length
    ? rows.reduce((sum, p) => sum + p.runs, 0).toLocaleString() + " shared runs"
    : "nothing shared yet";

  if (!rows.length) {
    host.append(emptyCard("No shared runs yet",
      "Play a port with sharing on, then press Share on its session report."));
    return;
  }

  const head = el("div", "port-row port-head");
  for (const label of ["Port", "Avg fps", "1% low", "Runs", "Played", "Last run", "Trend"]) {
    head.append(el("span", "", label));
  }
  host.append(head);

  for (const row of rows) {
    const line = el("button", "port-row");
    line.type = "button";
    line.title = "Show only " + row.name;

    const name = el("span", "pr-name");
    name.append(document.createTextNode(row.name));
    if (row.gpu) name.append(el("small", "", row.gpu));
    line.append(name);
    line.append(el("span", "pr-stat accent", row.avg ? num(row.avg) : "—"));
    line.append(el("span", "pr-stat", row.low1 ? num(row.low1) : "—"));
    line.append(el("span", "pr-stat", String(row.runs)));
    line.append(el("span", "pr-stat", row.played ? duration(row.played) : "—"));
    line.append(el("span", "pr-stat muted", row.last_started ? whenDay(row.last_started) : "—"));

    const trend = sparkline(STATE.sessions
      .filter((s) => s.port === row.port && s.avg > 0)
      .slice(0, 8)
      .reverse()
      .map((s) => s.avg));
    const trendCell = el("span", "pr-stat trend");
    trendCell.append(trend || el("span", "pr-spark-empty"));
    line.append(trendCell);

    line.querySelectorAll(".pr-stat").forEach((cell, index) => {
      cell.dataset.label = ["Avg fps", "1% low", "Runs", "Played", "Last run", "Trend"][index];
    });

    line.onclick = () => {
      STATE.filter.port = row.port;
      STATE.shown = PAGE;
      document.getElementById("port-filter").value = row.port;
      syncUrl();
      renderAll();
      document.querySelector(".session-feed").scrollIntoView({ behavior: "smooth", block: "start" });
    };
    host.append(line);
  }
}

/* --------------------------------------------------------------------- feed */

function renderFeed(rows) {
  const host = document.getElementById("session-list");
  host.replaceChildren();
  const visible = rows.slice(0, STATE.shown);
  document.getElementById("list-note").textContent = rows.length
    ? visible.length + " of " + rows.length + " shown"
    : "";
  const more = document.getElementById("show-more");
  more.hidden = rows.length <= STATE.shown;
  more.onclick = () => {
    STATE.shown += PAGE;
    renderFeed(rows);
  };

  if (!rows.length) {
    host.append(emptyCard("No sessions for this view",
      "Change the filters above, or play a port with sharing on and press Share."));
    return;
  }

  for (const session of visible) {
    const os = system(session);
    const card = el("button", "run-card " + os);
    card.type = "button";

    if (session.has_shot) {
      // A shared screenshot is the best preview of the run: show the first one, lazily.
      const thumb = el("span", "rc-thumb");
      const img = el("img");
      img.loading = "lazy";
      img.decoding = "async";
      img.alt = "";
      img.src = API + "/api/session/" + encodeURIComponent(session.sid)
        + (session.shot_count ? "/shot/0" : "/shot");
      img.onerror = () => thumb.remove();
      thumb.append(img);
      card.append(thumb);
    }

    const head = el("div", "rc-head");
    head.append(el("span", "rc-port", session.name), osChip(os),
      el("time", "rc-when", when(session.started)));
    card.append(head);

    const figures = el("div", "rc-figures");
    const avg = el("span", "rc-avg");
    avg.append(el("b", "", session.avg ? num(session.avg) : "—"),
      el("small", "", session.avg ? "avg fps" : "no frame data"));
    const low = el("span", "rc-low");
    low.append(el("b", "", session.low1 ? num(session.low1) : "—"), el("small", "", "1% low"));
    const played = el("span", "rc-duration");
    played.append(el("b", "", duration(session.seconds)), el("small", "", "played"));
    figures.append(avg);
    if (session.avg || session.low1) figures.append(low);
    figures.append(played);
    card.append(figures);

    const foot = el("div", "rc-foot");
    foot.append(el("span", "rc-build", session.build || "build unknown"));
    if (session.shot_count) {
      foot.append(el("span", "rc-shots",
        session.shot_count + (session.shot_count === 1 ? " screenshot" : " screenshots")));
    }
    if (session.machine) foot.append(el("span", "rc-machine", session.machine));
    card.append(foot);

    card.onclick = () => openSession(session.sid);
    host.append(card);
  }
}

function emptyCard(title, text) {
  const box = el("div", "empty-card");
  box.append(el("b", "", title), el("span", "", text));
  return box;
}

/* ------------------------------------------------------------------- detail */

async function openSession(sid) {
  const panel = document.getElementById("detail-panel");
  const host = document.getElementById("detail");
  panel.hidden = false;
  host.replaceChildren(el("p", "note", "Reading the session…"));
  const url = new URL(location.href);
  url.searchParams.set("session", sid);
  history.replaceState(null, "", url);
  panel.scrollIntoView({ behavior: "smooth", block: "start" });
  try {
    const session = await get("/api/session/" + encodeURIComponent(sid));
    STATE.detail = session;
    renderDetail(session);
  } catch (error) {
    host.replaceChildren(el("p", "note", "Could not read that session: " + error.message));
  }
}

function delta(value, base, unit, digits = 1) {
  if (!Number.isFinite(value) || !Number.isFinite(base) || base <= 0 || value <= 0) return null;
  const diff = value - base;
  const box = el("span", "delta " + (diff >= 0 ? "up" : "down"));
  box.append(el("b", "", (diff >= 0 ? "+" : "") + diff.toFixed(digits)),
    el("small", "", unit + " vs port avg"));
  return box;
}

function renderDetail(session) {
  const host = document.getElementById("detail");
  host.replaceChildren();
  document.getElementById("detail-title").textContent = session.name + " · " + (session.build || "build unknown");
  document.getElementById("detail-eyebrow").textContent =
    SYSTEM_LABEL[system(session)] + " · " + when(session.started);
  document.getElementById("detail-copy").onclick = async () => {
    const url = location.href;
    try {
      await navigator.clipboard.writeText(url);
      document.getElementById("detail-copy").textContent = "Link copied";
      setTimeout(() => { document.getElementById("detail-copy").textContent = "Copy link"; }, 1600);
    } catch {
      window.prompt("Copy this link", url);
    }
  };

  const meta = el("div", "detail-meta");
  meta.append(osChip(session.os));
  meta.append(el("span", "meta-chip", duration(session.seconds) + " played"));
  meta.append(el("span", "meta-chip", session.whole
    ? "whole session measured"
    : duration(session.measured) + " measured"));
  if (session.version) meta.append(el("span", "meta-chip", "launcher " + session.version));
  if (session.frames) meta.append(el("span", "meta-chip", session.frames.toLocaleString() + " frames"));
  host.append(meta);

  const port = STATE.ports.find((p) => p.port === session.port);
  const figures = el("div", "detail-figures");
  figures.append(detailFigure("Average", session.avg ? num(session.avg) : "—", "fps", "avg",
    port?.avg ? delta(session.avg, port.avg, "fps") : null));
  figures.append(detailFigure("1% low", session.low1 ? num(session.low1) : "—", "fps", "low",
    port?.low1 ? delta(session.low1, port.low1, "fps") : null));
  figures.append(detailFigure("Median", session.median ? num(session.median) : "—", "fps", "median", null));
  figures.append(detailFigure("5% low", session.low5 ? num(session.low5) : "—", "fps", "low5", null));
  host.append(figures);

  if (Array.isArray(session.samples) && session.samples.length > 1) {
    const chartCard = el("div", "detail-chart-card");
    const head = el("div", "chart-head");
    head.append(el("h3", "", "Frame rate over the session"));
    head.append(el("span", "note", "measured after the first two minutes · hover for a reading"));
    chartCard.append(head);
    const wrap = el("div", "chart-wrap");
    const canvas = el("canvas", "session-chart");
    const tip = el("div", "chart-tip");
    tip.hidden = true;
    wrap.append(canvas, tip);
    chartCard.append(wrap);
    host.append(chartCard);
    requestAnimationFrame(() => attachChart(canvas, tip, session));
  }

  if (Array.isArray(session.bands) && session.bands.length) {
    const bandCard = el("div", "detail-band-card");
    const bandHead = el("div", "chart-head");
    bandHead.append(el("h3", "", "Time in each frame-rate band"));
    bandHead.append(el("span", "note", "the share of measured time spent at each rate"));
    bandCard.append(bandHead);
    const peak = Math.max(1, ...session.bands.map((b) => b.percent || 0));
    for (const band of session.bands) {
      const row = el("div", "band-row");
      row.append(el("span", "n", band.label));
      const track = el("div", "band-track");
      const fill = el("div", "band-fill");
      fill.style.width = Math.max(0, Math.min(100, (band.percent || 0) / peak * 100)) + "%";
      const strength = 0.28 + 0.62 * ((band.percent || 0) / peak);
      fill.style.background = "rgba(123,92,255," + strength.toFixed(2) + ")";
      track.append(fill);
      row.append(track, el("span", "n", num(band.seconds) + " s · " + num(band.percent) + "%"));
      bandCard.append(row);
    }
    host.append(bandCard);
  }

  const more = el("details", "detail-more");
  more.append(el("summary", "", "Machine & memory"));
  const grid = el("div", "detail-more-grid");
  grid.append(detailMore("Frames", session.frames ? session.frames.toLocaleString() : "—"));
  grid.append(detailMore("Peak memory", bytes(session.peak_working_set)));
  grid.append(detailMore("Peak RAM", session.peak_ram ? num(session.peak_ram) + "%" : "—"));
  grid.append(detailMore("Peak VRAM", session.peak_vram ? num(session.peak_vram) + " GB" : "—"));
  grid.append(detailMore("Average CPU", session.avg_cpu ? num(session.avg_cpu) + "%" : "—"));
  if (session.gpu) grid.append(detailMore("GPU", session.gpu));
  if (session.machine) grid.append(detailMore("Machine", session.machine));
  more.append(grid);
  host.append(more);

  if (Array.isArray(session.notes) && session.notes.length) {
    const notes = el("details", "detail-more");
    notes.append(el("summary", "", "What the run reported"));
    const list = el("ul", "session-notes");
    for (const note of session.notes) list.append(el("li", "", note));
    notes.append(list);
    host.append(notes);
  }

  const shots = Array.isArray(session.shots) && session.shots.length
    ? session.shots
    : (session.shot_url ? [{ url: session.shot_url, at: null }] : []);
  if (shots.length) {
    const gallery = el("div", "detail-shots");
    gallery.append(el("h3", "", shots.length === 1 ? "Screenshot" : "Screenshots · " + shots.length));
    const gridShots = el("div", "shot-grid");
    for (const shot of shots) {
      const link = el("a");
      link.href = API + shot.url;
      link.target = "_blank";
      link.rel = "noopener";
      const image = el("img");
      image.src = API + shot.url;
      image.alt = "Screenshot from " + session.name + (shot.at != null ? " at " + duration(shot.at) : "");
      image.loading = "lazy";
      link.append(image);
      const figure = el("figure", "shot-figure");
      figure.append(link, el("figcaption", "", shot.at != null
        ? "at " + duration(shot.at) + " into the session"
        : "from the report"));
      gridShots.append(figure);
    }
    gallery.append(gridShots);
    host.append(gallery);
  }
}

function detailFigure(label, value, unit, cls, extra) {
  const box = el("div", "detail-figure " + (cls || ""));
  box.append(el("span", "v", value), el("span", "u", unit), el("span", "k", label));
  if (extra) box.append(extra);
  return box;
}

function detailMore(label, value) {
  const box = el("div", "detail-more-row");
  box.append(el("span", "k", label), el("span", "v", value));
  return box;
}

/* -------------------------------------------------------------------- chart */

function attachChart(canvas, tip, session) {
  const samples = session.samples.map((s) => ({ t: Number(s.t) || 0, fps: Number(s.fps) || 0 }));
  const median = Number(session.median) || 0;
  if (!samples.some((s) => s.fps > 0)) {
    canvas.hidden = true;
    tip.hidden = true;
    const empty = el("div", "plot-empty");
    empty.style.height = "200px";
    empty.setAttribute("role", "img");
    empty.setAttribute("aria-label", "Frame rate over the session: no data");
    const blur = el("div", "plot-blur");
    blur.setAttribute("aria-hidden", "true");
    blur.innerHTML = '<svg viewBox="0 0 100 30" preserveAspectRatio="none">'
      + '<path class="area" d="M0 24 L12 20 L24 23 L36 12 L48 16 L60 8 L72 14 L84 9 L100 13 L100 30 L0 30 Z"/>'
      + '<path class="line" d="M0 24 L12 20 L24 23 L36 12 L48 16 L60 8 L72 14 L84 9 L100 13"/></svg>';
    empty.append(blur, el("span", "plot-empty-note", "No data"));
    canvas.parentElement.append(empty);
    return;
  }
  let hover = -1;
  let points = [];

  const draw = () => {
    const dpr = window.devicePixelRatio || 1;
    const width = canvas.clientWidth || 600;
    const height = canvas.clientHeight || 210;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const values = samples.map((s) => s.fps);
    const times = samples.map((s) => s.t);
    const top = Math.max(10, Math.ceil(Math.max(...values, median) * 1.12));
    const left = 38;
    const bottom = 20;
    const plotW = width - left - 10;
    const plotH = height - bottom - 10;
    const start = times[0];
    const span = Math.max(1, times[times.length - 1] - start);
    const yOf = (value) => 10 + plotH - (Math.min(value, top) / top) * plotH;

    ctx.font = "10px " + getComputedStyle(document.documentElement).getPropertyValue("--mono");
    ctx.lineWidth = 1;
    for (let i = 0; i <= 2; i++) {
      const y = 10 + (plotH * i) / 2;
      ctx.strokeStyle = "#23272D";
      ctx.beginPath();
      ctx.moveTo(left, y);
      ctx.lineTo(left + plotW, y);
      ctx.stroke();
      ctx.fillStyle = "#7E8792";
      ctx.fillText(String(Math.round(top - (top * i) / 2)), 4, y + 3);
    }

    points = values.map((value, index) => [left + ((times[index] - start) / span) * plotW, yOf(value)]);

    const fill = ctx.createLinearGradient(0, 10, 0, 10 + plotH);
    fill.addColorStop(0, "rgba(156,107,255,0.34)");
    fill.addColorStop(1, "rgba(123,92,255,0.02)");
    ctx.beginPath();
    ctx.moveTo(points[0][0], 10 + plotH);
    for (const point of points) ctx.lineTo(point[0], point[1]);
    ctx.lineTo(points[points.length - 1][0], 10 + plotH);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();

    if (median > 0) {
      const y = yOf(median);
      ctx.save();
      ctx.setLineDash([3, 4]);
      ctx.strokeStyle = "rgba(230,232,234,0.42)";
      ctx.beginPath();
      ctx.moveTo(left, y);
      ctx.lineTo(left + plotW, y);
      ctx.stroke();
      ctx.restore();
      ctx.fillStyle = "#9AA2AD";
      const text = "median " + median.toFixed(1);
      ctx.fillText(text, left + plotW - ctx.measureText(text).width, y - 4);
    }

    ctx.beginPath();
    points.forEach((point, index) => (index ? ctx.lineTo(point[0], point[1]) : ctx.moveTo(point[0], point[1])));
    ctx.strokeStyle = "#B48CFF";
    ctx.lineWidth = 1.8;
    ctx.stroke();

    ctx.fillStyle = "#7E8792";
    ctx.fillText(Math.round(start / 60) + " min", left, height - 5);
    const endText = Math.round(times[times.length - 1] / 60) + " min";
    ctx.fillText(endText, left + plotW - ctx.measureText(endText).width, height - 5);

    if (hover >= 0 && hover < points.length) {
      const [x, y] = points[hover];
      ctx.strokeStyle = "rgba(180,140,255,0.55)";
      ctx.beginPath();
      ctx.moveTo(x, 10);
      ctx.lineTo(x, 10 + plotH);
      ctx.stroke();
      ctx.fillStyle = "#B48CFF";
      ctx.beginPath();
      ctx.arc(x, y, 3, 0, Math.PI * 2);
      ctx.fill();
      const at = times[hover];
      tip.hidden = false;
      tip.textContent = values[hover].toFixed(1) + " fps at " + duration(at);
      const flip = x > width * 0.6;
      tip.style.left = flip ? "auto" : Math.round(x + 10) + "px";
      tip.style.right = flip ? Math.round(width - x + 10) + "px" : "auto";
    } else {
      tip.hidden = true;
    }
  };

  const locate = (event) => {
    if (!points.length) return;
    const rect = canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    let best = 0;
    for (let i = 1; i < points.length; i++) {
      if (Math.abs(points[i][0] - x) < Math.abs(points[best][0] - x)) best = i;
    }
    hover = best;
    draw();
  };

  canvas.addEventListener("pointermove", locate);
  canvas.addEventListener("pointerleave", () => { hover = -1; draw(); });
  window.addEventListener("resize", draw, { passive: true });
  draw();
}

/* ---------------------------------------------------------------- filtering */

function fillChoices() {
  const select = document.getElementById("port-filter");
  const names = STATE.ports.map((p) => [p.port, p.name]).sort((a, b) => a[1].localeCompare(b[1]));
  select.replaceChildren(el("option", "", "All ports"));
  select.firstChild.value = "";
  for (const [id, name] of names) {
    const option = el("option", "", name);
    option.value = id;
    select.append(option);
  }
  select.value = names.some(([id]) => id === STATE.filter.port) ? STATE.filter.port : "";
  STATE.filter.port = select.value;

  const bind = (id, key) => {
    const control = document.getElementById(id);
    control.value = STATE.filter[key];
    control.onchange = () => {
      STATE.filter[key] = control.value;
      STATE.shown = PAGE;
      syncUrl();
      renderAll();
    };
  };
  bind("os-filter", "os");
  bind("range-filter", "range");
  bind("sort-filter", "sort");
  select.onchange = () => {
    STATE.filter.port = select.value;
    STATE.shown = PAGE;
    syncUrl();
    renderAll();
  };
}

function renderAll() {
  const rows = visibleSessions();
  renderSummary(rows);
  renderPorts();
  renderFeed(rows);
}

document.getElementById("detail-close").onclick = () => {
  document.getElementById("detail-panel").hidden = true;
  const url = new URL(location.href);
  url.searchParams.delete("session");
  history.replaceState(null, "", url);
};

(async function start() {
  try {
    const data = await get("/api/sessions?limit=200");
    STATE.sessions = data.sessions || [];
    STATE.ports = data.ports || [];
    STATE.total = data.total || 0;
    STATE.played = data.played || 0;
    STATE.systems = data.systems || { windows: 0, linux: 0 };
    fillChoices();
    renderAll();
    const wanted = PARAMS.get("session");
    if (wanted) openSession(wanted);
  } catch (error) {
    document.getElementById("port-grid").replaceChildren(
      el("p", "note", "The board could not be read: " + error.message));
    document.getElementById("session-list").replaceChildren();
  }
})();
