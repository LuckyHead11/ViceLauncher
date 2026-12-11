/* Sessions: shared runs, port by port and one at a time. */

const API_PARAM = new URLSearchParams(location.search).get("api");
const API = API_PARAM === "local" ? "" : (API_PARAM || "https://vice.kirbybirdies.com");
const BAND_COLORS = {
  "<15": "#D2554A", "15-20": "#E08A3C", "20-25": "#F6C67C",
  "25-30": "#B44BE4", "30-40": "#7B5CFF", "40-60": "#5B8DEF", "60+": "#4F9E6A",
};
const SYSTEM_LABEL = { windows: "Windows", linux: "Linux" };
const PAGE = 12;

const STATE = {
  sessions: [],
  ports: [],
  total: 0,
  played: 0,
  systems: { windows: 0, linux: 0 },
  filter: new URLSearchParams(location.search).get("port") || "",
  shown: PAGE,
  detail: null,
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
    return Math.floor(secs / 3600) + " h " + String(Math.floor(secs % 3600 / 60)).padStart(2, "0") + " min";
  }
  if (secs >= 60) return Math.floor(secs / 60) + " min " + String(Math.floor(secs % 60)).padStart(2, "0") + " s";
  return Math.round(secs) + " s";
}

function when(epoch) {
  if (!epoch) return "—";
  return new Date(epoch * 1000).toLocaleString(undefined,
    { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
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

function gpuClass(gpu) {
  const text = String(gpu || "").toLowerCase();
  if (text.includes("nvidia") || text.includes("geforce") || text.includes("rtx")) return "nvidia";
  if (text.includes("amd") || text.includes("radeon")) return "amd";
  return "any";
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

function fillFilter() {
  const select = document.getElementById("port-filter");
  const wanted = STATE.filter;
  const names = STATE.ports.map((p) => [p.port, p.name]).sort((a, b) => a[1].localeCompare(b[1]));
  select.replaceChildren(el("option", "", "All ports"));
  select.firstChild.value = "";
  for (const [id, name] of names) {
    const option = el("option", "", name);
    option.value = id;
    select.append(option);
  }
  select.value = names.some(([id]) => id === wanted) ? wanted : "";
  STATE.filter = select.value;
  select.onchange = () => {
    STATE.filter = select.value;
    STATE.shown = PAGE;
    const url = new URL(location.href);
    if (STATE.filter) url.searchParams.set("port", STATE.filter);
    else url.searchParams.delete("port");
    history.replaceState(null, "", url);
    renderAll();
  };
}

function shownPorts() {
  return STATE.ports.filter((p) => !STATE.filter || p.port === STATE.filter);
}

function shownSessions() {
  return STATE.sessions.filter((s) => !STATE.filter || s.port === STATE.filter);
}

function renderAll() {
  renderSummary();
  renderPorts();
  renderFeed();
}

function renderSummary() {
  const ports = shownPorts();
  const sessions = shownSessions();
  const reports = STATE.filter ? sessions.length : STATE.total;
  const played = STATE.filter
    ? ports.reduce((sum, p) => sum + (p.played || 0), 0)
    : STATE.played;
  const systems = STATE.filter
    ? ports.reduce((all, p) => ({
        windows: all.windows + ((p.systems && p.systems.windows) || 0),
        linux: all.linux + ((p.systems && p.systems.linux) || 0),
      }), { windows: 0, linux: 0 })
    : STATE.systems;
  const win = systems.windows || 0;
  const lin = systems.linux || 0;
  const total = win + lin;

  document.getElementById("sum-reports").textContent = reports.toLocaleString();
  document.getElementById("sum-ports").textContent =
    "across " + ports.length + (ports.length === 1 ? " port" : " ports");
  document.getElementById("sum-played").textContent = played ? duration(played) : "—";
  document.getElementById("sum-average").textContent =
    reports && played ? duration(played / reports) : "—";

  const systemValue = total ? Math.round(win * 100 / total) + "% Windows" : "—";
  document.getElementById("sum-systems").textContent = systemValue;
  document.getElementById("sum-system-note").textContent = total ? systemsLine(systems) : "no shared runs yet";
  const split = document.getElementById("sum-split");
  const winPart = split.children[0];
  const linPart = split.children[1];
  winPart.style.width = total ? (win * 100 / total) + "%" : "0";
  linPart.style.width = total ? (lin * 100 / total) + "%" : "0";
}

function renderPorts() {
  const host = document.getElementById("port-grid");
  host.replaceChildren();
  const rows = shownPorts().sort((a, b) => (b.last_started || 0) - (a.last_started || 0));
  document.getElementById("port-note").textContent = rows.length
    ? rows.reduce((sum, p) => sum + p.runs, 0).toLocaleString() + " shared runs"
    : "nothing shared yet";

  if (!rows.length) {
    host.append(emptyCard("No shared runs yet",
      "Play a port with sharing on, then press Share on its session report."));
    return;
  }

  for (const row of rows) {
    const card = el("button", "port-run-card " + gpuClass(row.gpu));
    card.type = "button";
    card.title = "Show only " + row.name;
    const head = el("div", "pr-head");
    head.append(el("span", "pr-name", row.name));
    head.append(el("span", "pr-gpu", row.gpu || "any GPU"));
    card.append(head);

    const figures = el("div", "pr-figures");
    const avg = el("span", "pr-avg");
    avg.append(el("b", "", row.avg ? num(row.avg) : "—"), el("small", "", "avg fps"));
    const low = el("span", "pr-low");
    low.append(el("b", "", row.low1 ? num(row.low1) : "—"), el("small", "", "1% low"));
    const runs = el("span", "pr-runs");
    runs.append(el("b", "", String(row.runs)), el("small", "", row.runs === 1 ? "run" : "runs"));
    figures.append(avg, low, runs);
    card.append(figures);

    const meta = el("div", "pr-meta");
    meta.append(el("span", "", row.played ? duration(row.played) + " played" : "no time yet"));
    meta.append(el("span", "", row.peak_vram ? num(row.peak_vram) + " GB VRAM" : "VRAM —"));
    meta.append(el("span", "pr-when", when(row.last_started)));
    card.append(meta);

    const systems = row.systems || {};
    const win = systems.windows || 0;
    const lin = systems.linux || 0;
    const sum = win + lin;
    if (sum) {
      const bar = el("div", "pr-systems");
      const w = el("span", "win");
      const l = el("span", "lin");
      w.style.width = (win * 100 / sum) + "%";
      l.style.width = (lin * 100 / sum) + "%";
      bar.append(w, l);
      card.append(bar);
    }

    card.onclick = () => {
      STATE.filter = row.port;
      STATE.shown = PAGE;
      document.getElementById("port-filter").value = row.port;
      const url = new URL(location.href);
      url.searchParams.set("port", row.port);
      history.replaceState(null, "", url);
      renderAll();
      document.querySelector(".session-feed").scrollIntoView({ behavior: "smooth", block: "start" });
    };
    host.append(card);
  }
}

function renderFeed() {
  const host = document.getElementById("session-list");
  host.replaceChildren();
  const rows = shownSessions();
  const visible = rows.slice(0, STATE.shown);
  document.getElementById("list-note").textContent = rows.length
    ? visible.length + " of " + rows.length + " shown"
    : "";
  const more = document.getElementById("show-more");
  more.hidden = rows.length <= STATE.shown;
  more.onclick = () => {
    STATE.shown += PAGE;
    renderFeed();
  };

  if (!rows.length) {
    host.append(emptyCard("No sessions for this port yet",
      "The launcher keeps the last sessions locally; press Share on one to put it here."));
    return;
  }

  for (const session of visible) {
    const os = system(session);
    const card = el("button", "run-card " + os);
    card.type = "button";
    const head = el("div", "rc-head");
    const name = el("span", "rc-port", session.name);
    head.append(name, osChip(os), el("time", "rc-when", when(session.started)));
    card.append(head);

    const figures = el("div", "rc-figures");
    const avg = el("span", "rc-avg");
    avg.append(el("b", "", session.avg ? num(session.avg) : "—"),
      el("small", "", session.avg ? "avg fps" : "no frame data"));
    const low = el("span", "rc-low");
    low.append(el("b", "", session.low1 ? num(session.low1) : "—"), el("small", "", "1% low"));
    const played = el("span", "rc-duration");
    played.append(el("b", "", duration(session.seconds)), el("small", "", "played"));
    figures.append(avg, low, played);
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

function renderDetail(session) {
  const host = document.getElementById("detail");
  host.replaceChildren();
  document.getElementById("detail-title").textContent = session.name + " · " + (session.build || "build unknown");
  document.getElementById("detail-eyebrow").textContent =
    SYSTEM_LABEL[system(session)] + " · " + when(session.started);

  const meta = el("div", "detail-meta");
  meta.append(osChip(session.os));
  meta.append(el("span", "meta-chip", duration(session.seconds) + " played"));
  meta.append(el("span", "meta-chip", session.whole
    ? "whole session measured"
    : duration(session.measured) + " measured"));
  if (session.version) meta.append(el("span", "meta-chip", "launcher " + session.version));
  host.append(meta);

  const figures = el("div", "detail-figures");
  figures.append(detailFigure("Average", session.avg ? num(session.avg) : "—", "fps", "avg"));
  figures.append(detailFigure("1% low", session.low1 ? num(session.low1) : "—", "fps", "low"));
  figures.append(detailFigure("Median", session.median ? num(session.median) : "—", "fps", "median"));
  figures.append(detailFigure("5% low", session.low5 ? num(session.low5) : "—", "fps", "low5"));
  host.append(figures);

  if (Array.isArray(session.samples) && session.samples.length > 1) {
    const chartCard = el("div", "detail-chart-card");
    const head = el("div", "chart-head");
    head.append(el("h3", "", "Frame rate over the session"));
    head.append(el("span", "note", "measured after the first two minutes"));
    chartCard.append(head);
    const canvas = el("canvas", "session-chart");
    canvas.height = 200;
    chartCard.append(canvas);
    host.append(chartCard);
    requestAnimationFrame(() => drawChart(canvas, session.samples));
  }

  if (Array.isArray(session.bands) && session.bands.length) {
    const bandCard = el("div", "detail-band-card");
    bandCard.append(el("h3", "", "Time in each frame-rate band"));
    const peak = Math.max(1, ...session.bands.map((b) => b.percent || 0));
    for (const band of session.bands) {
      const row = el("div", "band-row");
      row.append(el("span", "n", band.label));
      const track = el("div", "band-track");
      const fill = el("div", "band-fill");
      fill.style.width = Math.max(0, Math.min(100, (band.percent || 0) / peak * 100)) + "%";
      fill.style.background = BAND_COLORS[band.label] || "#7B5CFF";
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

function detailFigure(label, value, unit, cls) {
  const box = el("div", "detail-figure " + (cls || ""));
  box.append(el("span", "v", value), el("span", "u", unit), el("span", "k", label));
  return box;
}

function detailMore(label, value) {
  const box = el("div", "detail-more-row");
  box.append(el("span", "k", label), el("span", "v", value));
  return box;
}

function drawChart(canvas, samples) {
  const dpr = window.devicePixelRatio || 1;
  const width = canvas.clientWidth || 600;
  const height = canvas.clientHeight || 200;
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);
  const ctx = canvas.getContext("2d");
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, width, height);

  const values = samples.map((s) => Number(s.fps) || 0);
  const times = samples.map((s) => Number(s.t) || 0);
  const top = Math.max(10, Math.ceil(Math.max(...values) * 1.12));
  const left = 34;
  const bottom = 18;
  const plotW = width - left - 8;
  const plotH = height - bottom - 8;
  const start = times[0];
  const span = Math.max(1, times[times.length - 1] - start);

  ctx.strokeStyle = "#2A2F36";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#8A929D";
  ctx.font = "10px " + getComputedStyle(document.documentElement).getPropertyValue("--mono");
  ctx.beginPath();
  for (let i = 0; i <= 2; i++) {
    const y = 8 + (plotH * i) / 2;
    ctx.moveTo(left, y);
    ctx.lineTo(left + plotW, y);
    const value = Math.round(top - (top * i) / 2);
    ctx.fillText(String(value), 4, y + 3);
  }
  ctx.stroke();

  const points = values.map((value, index) => [
    left + ((times[index] - start) / span) * plotW,
    8 + plotH - (Math.min(value, top) / top) * plotH,
  ]);

  const fill = ctx.createLinearGradient(0, 8, 0, 8 + plotH);
  fill.addColorStop(0, "rgba(156,107,255,0.38)");
  fill.addColorStop(1, "rgba(123,92,255,0.02)");
  ctx.beginPath();
  ctx.moveTo(points[0][0], 8 + plotH);
  for (const point of points) ctx.lineTo(point[0], point[1]);
  ctx.lineTo(points[points.length - 1][0], 8 + plotH);
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();

  ctx.beginPath();
  points.forEach((point, index) => (index ? ctx.lineTo(point[0], point[1]) : ctx.moveTo(point[0], point[1])));
  ctx.strokeStyle = "#B48CFF";
  ctx.lineWidth = 2;
  ctx.stroke();

  ctx.fillStyle = "#8A929D";
  ctx.fillText(Math.round(start / 60) + " min", left, height - 4);
  const endText = Math.round(times[times.length - 1] / 60) + " min";
  ctx.fillText(endText, left + plotW - ctx.measureText(endText).width, height - 4);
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
    fillFilter();
    renderAll();
    const wanted = new URLSearchParams(location.search).get("session");
    if (wanted) openSession(wanted);
  } catch (error) {
    document.getElementById("port-grid").replaceChildren(
      el("p", "note", "The board could not be read: " + error.message));
    document.getElementById("session-list").replaceChildren();
  }
})();
