/* Sessions: shared play reports, port by port and one at a time. */

const API = new URLSearchParams(location.search).get("api") || "https://vice.kirbybirdies.com";
const BAND_COLORS = {
  "<15": "#D2554A", "15-20": "#E08A3C", "20-25": "#F6C67C",
  "25-30": "#B44BE4", "30-40": "#7B5CFF", "40-60": "#5B8DEF", "60+": "#4F9E6A",
};
const SYSTEM_LABEL = { windows: "Windows", linux: "Linux" };

const STATE = {
  sessions: [],
  ports: [],
  total: 0,
  played: 0,
  systems: { windows: 0, linux: 0 },
  filter: new URLSearchParams(location.search).get("port") || "",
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
  if (secs >= 3600) return Math.floor(secs / 3600) + " h " + String(Math.floor(secs % 3600 / 60)).padStart(2, "0") + " min";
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

function systemChip(os, runs) {
  const chip = el("span", "chip os " + system({ os }));
  chip.append(el("span", "dot"), document.createTextNode(SYSTEM_LABEL[system({ os })]));
  if (runs !== undefined) chip.append(el("b", "", String(runs)));
  return chip;
}

function systemsLine(systems) {
  const parts = [];
  if (systems && systems.windows) parts.push("Windows " + systems.windows);
  if (systems && systems.linux) parts.push("Linux " + systems.linux);
  return parts.join(" · ");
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
    const url = new URL(location.href);
    if (STATE.filter) url.searchParams.set("port", STATE.filter);
    else url.searchParams.delete("port");
    history.replaceState(null, "", url);
    renderSummary();
    renderPorts();
    renderList();
  };
}

function shownPorts() {
  return STATE.ports.filter((p) => !STATE.filter || p.port === STATE.filter);
}

function shownSessions() {
  return STATE.sessions.filter((s) => !STATE.filter || s.port === STATE.filter);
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

  document.getElementById("sum-reports").textContent = reports.toLocaleString();
  document.getElementById("sum-ports").textContent =
    ports.length + (ports.length === 1 ? " port" : " ports") + (STATE.filter ? "" : " with shared reports");
  document.getElementById("sum-played").textContent = played ? duration(played) : "—";
  document.getElementById("sum-systems").textContent = systemsLine(systems) || "—";
  const last = sessions.reduce((newest, s) => Math.max(newest, s.started || 0), 0);
  document.getElementById("sum-last").textContent = last ? when(last) : "—";
}

function renderPorts() {
  const host = document.getElementById("port-table");
  host.replaceChildren();
  const rows = shownPorts();
  document.getElementById("port-note").textContent = rows.length
    ? rows.reduce((sum, p) => sum + p.runs, 0) + " shared reports"
    : "nothing shared yet";

  if (!rows.length) {
    host.append(el("p", "note", "No port has a shared session yet. Play a port, then press Share on its report."));
    return;
  }

  const table = el("table", "session-table");
  const head = el("tr");
  for (const label of ["Port", "Runs", "Played", "Avg fps", "1% low", "Peak memory", "Peak VRAM", "Last session"]) {
    head.append(el("th", label === "Port" ? "" : "num", label));
  }
  table.append(el("thead"));
  table.lastChild.append(head);
  const body = el("tbody");
  for (const row of rows) {
    const line = el("tr");
    const name = el("td", "");
    const link = el("button", "linkish", row.name);
    link.type = "button";
    link.onclick = () => {
      STATE.filter = row.port;
      document.getElementById("port-filter").value = row.port;
      renderSummary();
      renderPorts();
      renderList();
    };
    name.append(link, el("span", "note", " · " + row.gpu));
    const systems = el("div", "systems");
    if (row.systems && row.systems.windows) systems.append(systemChip("windows", row.systems.windows));
    if (row.systems && row.systems.linux) systems.append(systemChip("linux", row.systems.linux));
    if (systems.childNodes.length) name.append(systems);
    line.append(
      name,
      el("td", "num", String(row.runs)),
      el("td", "num", row.played ? duration(row.played) : "—"),
      el("td", "num strong", row.avg ? num(row.avg) : "—"),
      el("td", "num", row.low1 ? num(row.low1) : "—"),
      el("td", "num", bytes(row.peak_mem)),
      el("td", "num", row.peak_vram ? num(row.peak_vram) + " GB" : "—"),
      el("td", "num", when(row.last_started)),
    );
    body.append(line);
  }
  table.append(body);
  host.append(table);
}

function renderList() {
  const host = document.getElementById("session-list");
  host.replaceChildren();
  const rows = shownSessions();
  document.getElementById("list-note").textContent = rows.length ? rows.length + " shown" : "";

  if (!rows.length) {
    host.append(el("p", "note", "Nothing here yet. The launcher keeps the last 20 sessions per port; press Share on one to put it on the board."));
    return;
  }

  for (const session of rows) {
    const card = el("button", "session-card");
    card.type = "button";
    const top = el("div", "top");
    const title = el("span", "title");
    title.append(el("b", "", session.name), systemChip(session.os));
    top.append(title, el("span", "note", when(session.started)));
    card.append(top);
    card.append(el("div", "note", (session.build || "build unknown") + " · played " + duration(session.seconds)));
    const stats = el("div", "card-stats");
    stats.append(el("span", "strong", session.avg ? num(session.avg) + " fps" : "no frame data"));
    if (session.low1) stats.append(el("span", "note", "1% low " + num(session.low1)));
    if (session.peak_working_set) stats.append(el("span", "note", bytes(session.peak_working_set)));
    if (session.shot_count) stats.append(el("span", "note",
      session.shot_count + (session.shot_count === 1 ? " screenshot" : " screenshots")));
    card.append(stats);
    if (session.machine) card.append(el("div", "note clip", session.machine));
    card.onclick = () => openSession(session.sid);
    host.append(card);
  }
}

async function openSession(sid) {
  const panel = document.getElementById("detail-panel");
  const host = document.getElementById("detail");
  panel.hidden = false;
  host.replaceChildren(el("p", "note", "Reading the session…"));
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
  document.getElementById("detail-title").textContent =
    session.name + " · " + (session.build || "build unknown");

  const meta = el("p", "note detail-meta");
  meta.append(systemChip(session.os));
  meta.append(document.createTextNode(
    " " + when(session.started) + " · played " + duration(session.seconds) +
    (session.whole
      ? " · the whole session (shorter than two minutes)"
      : " · " + duration(session.measured) + " measured after the first two minutes")));
  host.append(meta);

  const stats = el("div", "session-stats");
  const cell = (label, value) => {
    const box = el("div", "session-stat");
    box.append(el("span", "v", value), el("span", "k", label));
    stats.append(box);
  };
  cell("Average", session.avg ? num(session.avg) + " fps" : "—");
  cell("Median", session.median ? num(session.median) + " fps" : "—");
  cell("5% low", session.low5 ? num(session.low5) + " fps" : "—");
  cell("1% low", session.low1 ? num(session.low1) + " fps" : "—");
  cell("Frames", session.frames ? session.frames.toLocaleString() : "—");
  cell("Played", duration(session.seconds));
  cell("Peak memory", bytes(session.peak_working_set));
  cell("Peak RAM", session.peak_ram ? num(session.peak_ram) + "%" : "—");
  cell("Peak VRAM", session.peak_vram ? num(session.peak_vram) + " GB" : "—");
  cell("Average CPU", session.avg_cpu ? num(session.avg_cpu) + "%" : "—");
  host.append(stats);

  if (session.machine) {
    const machine = el("p", "note", session.machine +
      (session.version ? " · launcher " + session.version : ""));
    host.append(machine);
  }

  if (Array.isArray(session.samples) && session.samples.length > 1) {
    host.append(el("h3", "detail-h", "Frame rate over the session"));
    const canvas = el("canvas", "session-chart");
    canvas.height = 170;
    host.append(canvas);
    requestAnimationFrame(() => drawChart(canvas, session.samples));
  }

  if (Array.isArray(session.bands) && session.bands.length) {
    host.append(el("h3", "detail-h", "Time in each frame-rate band"));
    const list = el("div");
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
      list.append(row);
    }
    host.append(list);
  }

  if (Array.isArray(session.notes) && session.notes.length) {
    host.append(el("h3", "detail-h", "What the run reported"));
    const notes = el("ul", "session-notes");
    for (const note of session.notes) notes.append(el("li", "", note));
    host.append(notes);
  }

  const shots = Array.isArray(session.shots) && session.shots.length
    ? session.shots
    : (session.shot_url ? [{ url: session.shot_url, at: null }] : []);
  if (shots.length) {
    host.append(el("h3", "detail-h", shots.length === 1 ? "Screenshot" : "Screenshots · " + shots.length));
    const grid = el("div", "shot-grid");
    for (const shot of shots) {
      const link = el("a");
      link.href = API + shot.url;
      link.target = "_blank";
      link.rel = "noopener";
      const image = el("img");
      image.src = API + shot.url;
      image.alt = "Screenshot from " + session.name +
        (shot.at != null ? " at " + duration(shot.at) : "");
      image.loading = "lazy";
      link.append(image);
      const figure = el("figure", "shot-figure");
      figure.append(link, el("figcaption", "", shot.at != null
        ? "at " + duration(shot.at) + " into the session"
        : "from the report"));
      grid.append(figure);
    }
    host.append(grid);
  }
}

function drawChart(canvas, samples) {
  const dpr = window.devicePixelRatio || 1;
  const width = canvas.clientWidth || 600;
  const height = canvas.clientHeight || 170;
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);
  const ctx = canvas.getContext("2d");
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, width, height);

  const values = samples.map((s) => Number(s.fps) || 0);
  const times = samples.map((s) => Number(s.t) || 0);
  const top = Math.max(10, Math.ceil(Math.max(...values) * 1.1));
  const left = 34;
  const bottom = 18;
  const plotW = width - left - 8;
  const plotH = height - bottom - 8;
  const start = times[0];
  const span = Math.max(1, times[times.length - 1] - start);

  ctx.strokeStyle = "#2A2F36";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#9AA2AD";
  ctx.font = "10px var(--mono)";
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

  ctx.beginPath();
  ctx.moveTo(points[0][0], 8 + plotH);
  for (const point of points) ctx.lineTo(point[0], point[1]);
  ctx.lineTo(points[points.length - 1][0], 8 + plotH);
  ctx.closePath();
  ctx.fillStyle = "rgba(123,92,255,0.18)";
  ctx.fill();

  ctx.beginPath();
  points.forEach((point, index) => (index ? ctx.lineTo(point[0], point[1]) : ctx.moveTo(point[0], point[1])));
  ctx.strokeStyle = "#9C6BFF";
  ctx.lineWidth = 1.6;
  ctx.stroke();

  ctx.fillStyle = "#9AA2AD";
  ctx.fillText(Math.round(start / 60) + " min", left, height - 4);
  const endText = Math.round(times[times.length - 1] / 60) + " min";
  ctx.fillText(endText, left + plotW - ctx.measureText(endText).width, height - 4);
}

document.getElementById("detail-close").onclick = () => {
  document.getElementById("detail-panel").hidden = true;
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
    renderSummary();
    renderPorts();
    renderList();
    const wanted = new URLSearchParams(location.search).get("session");
    if (wanted) openSession(wanted);
  } catch (error) {
    document.getElementById("port-table").replaceChildren(
      el("p", "note", "The board could not be read: " + error.message));
    document.getElementById("session-list").replaceChildren();
  }
})();
