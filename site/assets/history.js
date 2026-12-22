/* Activity: one chart per port, and one for the launcher itself, all zoomable together. */

const API = new URLSearchParams(location.search).get("api") || "https://vice.kirbybirdies.com";

/* A colour per port, in order of how busy they are. Violet first, since it is the house colour. */
const COLOURS = ["#7B5CFF", "#F2508C", "#F6C67C", "#4FC3F7", "#4F9E6A", "#B44BE4", "#F05252", "#5B8DEF"];

const MIN_SPAN = 15 * 60;          // a quarter hour, the width of one point
const STATE = { data: null, from: 0, to: 0, min: 0, max: 0, preset: 24 };

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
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

function clock(epoch, long, withDate) {
  const date = new Date(epoch * 1000);
  const hh = String(date.getHours()).padStart(2, "0");
  const mm = String(date.getMinutes()).padStart(2, "0");
  if (!long) return hh + ":" + mm;
  if (withDate) {
    const day = date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
    return day + " " + hh + ":" + mm;
  }
  const day = date.toLocaleDateString(undefined, { weekday: "short" });
  return day + " " + hh + ":" + mm;
}

/* One plot. Everything is drawn into an SVG sized to its container, so it stays crisp. */
/* A zero online count means the board lost its connection, not that people vanished. */
function isOffline(data, index) {
  const online = data.online[index];
  return online === null || online === undefined || online <= 0;
}

function drawEmptyPlot(host, height, label) {
  host.replaceChildren();
  host.classList.add("plot-empty");
  host.style.height = height + "px";
  host.setAttribute("role", "img");
  host.setAttribute("aria-label", label + ": no data in this range");
  const blur = el("div", "plot-blur");
  blur.setAttribute("aria-hidden", "true");
  blur.innerHTML = '<svg viewBox="0 0 100 30" preserveAspectRatio="none">'
    + '<path class="area" d="M0 24 L12 20 L24 23 L36 12 L48 16 L60 8 L72 14 L84 9 L100 13 L100 30 L0 30 Z"/>'
    + '<path class="line" d="M0 24 L12 20 L24 23 L36 12 L48 16 L60 8 L72 14 L84 9 L100 13"/></svg>';
  host.append(blur, el("span", "plot-empty-note", "No data"));
}

function drawPlot(host, series, colour, options) {
  const opts = options || {};
  host.replaceChildren();
  host.classList.remove("plot-empty");
  host.style.height = "";
  host.removeAttribute("role");
  host.removeAttribute("aria-label");

  const width = Math.max(260, host.clientWidth || 600);
  const height = opts.height || 140;
  const pad = { left: 34, right: 10, top: 10, bottom: 20 };
  const innerW = width - pad.left - pad.right;
  const innerH = height - pad.top - pad.bottom;

  const data = STATE.data;
  const from = STATE.from;
  const to = STATE.to;
  const span = Math.max(1, to - from);

  const values = [];
  for (let i = 0; i < data.at.length; i++) {
    const t = data.at[i];
    if (t < from || t > to || isOffline(data, i)) continue;
    const v = series[i];
    if (v !== null && v !== undefined) values.push(v);
  }
  const overlay = opts.overlay || null;
  const overlayValues = [];
  if (overlay) {
    for (let i = 0; i < data.at.length; i++) {
      const t = data.at[i];
      if (t < from || t > to || isOffline(data, i)) continue;
      const v = overlay.values[i];
      if (v !== null && v !== undefined) overlayValues.push(v);
    }
  }
  // A line that only sits on zero is not data: show the blurred placeholder instead.
  if (!values.some((v) => v > 0) && !overlayValues.some((v) => v > 0)) {
    drawEmptyPlot(host, height, opts.label || "activity over time");
    return null;
  }
  const peak = Math.max(1, ...values, ...overlayValues);
  const top = Math.max(1, Math.ceil(opts.top ? opts.top : peak));

  const x = (t) => pad.left + ((t - from) / span) * innerW;
  const y = (v) => pad.top + innerH - (v / top) * innerH;

  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("width", String(width));
  svg.setAttribute("height", String(height));
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", opts.label || "activity over time");

  const line = document.createElementNS("http://www.w3.org/2000/svg", "path");
  const area = document.createElementNS("http://www.w3.org/2000/svg", "path");

  // horizontal guides: whole numbers while the count is small, halves once it grows
  const guides = top <= 6 ? Array.from({ length: top + 1 }, (_, i) => i) : [0, top / 2, top];
  for (const v of guides) {
    const g = document.createElementNS("http://www.w3.org/2000/svg", "line");
    g.setAttribute("x1", String(pad.left));
    g.setAttribute("x2", String(width - pad.right));
    g.setAttribute("y1", String(y(v)));
    g.setAttribute("y2", String(y(v)));
    g.setAttribute("class", "grid");
    svg.append(g);

    const label = document.createElementNS("http://www.w3.org/2000/svg", "text");
    label.setAttribute("x", String(pad.left - 6));
    label.setAttribute("y", String(y(v) + 3.5));
    label.setAttribute("class", "tick");
    label.setAttribute("text-anchor", "end");
    label.textContent = String(Math.round(v * 10) / 10);
    svg.append(label);
  }

  // the line, broken where a slot has no data
  let d = "";
  let started = false;
  let firstX = null;
  let lastX = null;
  for (let i = 0; i < data.at.length; i++) {
    const t = data.at[i];
    if (t < from || t > to) continue;
    if (isOffline(data, i)) continue;
    const v = series[i];
    if (v === null || v === undefined) {
      started = false;
      continue;
    }
    const px = x(t);
    const py = y(v);
    d += (started ? "L" : "M") + px.toFixed(1) + " " + py.toFixed(1) + " ";
    started = true;
    if (firstX === null) firstX = px;
    lastX = px;
  }

  // the second series shares the same axes: players inside a port, not just launchers open
  let overlayPath = "";
  if (overlay) {
    let startedOverlay = false;
    for (let i = 0; i < data.at.length; i++) {
      const t = data.at[i];
      if (t < from || t > to) continue;
      if (isOffline(data, i)) continue;
      const v = overlay.values[i];
      if (v === null || v === undefined) {
        startedOverlay = false;
        continue;
      }
      overlayPath += (startedOverlay ? "L" : "M") + x(t).toFixed(1) + " " + y(v).toFixed(1) + " ";
      startedOverlay = true;
    }
  }

  if (d) {
    if (opts.fill && firstX !== null) {
      area.setAttribute("d", d + "L" + lastX.toFixed(1) + " " + y(0) + " L" + firstX.toFixed(1) + " " + y(0) + " Z");
      area.setAttribute("fill", colour);
      area.setAttribute("fill-opacity", "0.14");
      area.setAttribute("stroke", "none");
      svg.append(area);
    }
    line.setAttribute("d", d.trim());
    line.setAttribute("fill", "none");
    line.setAttribute("stroke", colour);
    line.setAttribute("stroke-width", "2");
    line.setAttribute("stroke-linejoin", "round");
    line.setAttribute("stroke-linecap", "round");
    svg.append(line);
    if (overlayPath) {
      const second = document.createElementNS("http://www.w3.org/2000/svg", "path");
      second.setAttribute("d", overlayPath.trim());
      second.setAttribute("fill", "none");
      second.setAttribute("stroke", overlay.colour);
      second.setAttribute("stroke-width", "2");
      second.setAttribute("stroke-linejoin", "round");
      second.setAttribute("stroke-linecap", "round");
      svg.append(second);
    }
  } else {
    const none = document.createElementNS("http://www.w3.org/2000/svg", "text");
    none.setAttribute("x", String(width / 2));
    none.setAttribute("y", String(height / 2));
    none.setAttribute("class", "tick");
    none.setAttribute("text-anchor", "middle");
    none.textContent = "no points in this window yet";
    svg.append(none);
  }

  // four time labels along the bottom
  const ticks = 4;
  for (let i = 0; i <= ticks; i++) {
    const t = from + (span * i) / ticks;
    const label = document.createElementNS("http://www.w3.org/2000/svg", "text");
    label.setAttribute("x", String(x(t)));
    label.setAttribute("y", String(height - 6));
    label.setAttribute("class", "tick");
    label.setAttribute("text-anchor", i === 0 ? "start" : i === ticks ? "end" : "middle");
    label.textContent = clock(t, span > 36 * 3600, span > 2 * 86400);
    svg.append(label);
  }

  // hover: a line and a readout
  const cross = document.createElementNS("http://www.w3.org/2000/svg", "line");
  cross.setAttribute("class", "cross");
  cross.setAttribute("y1", String(pad.top));
  cross.setAttribute("y2", String(pad.top + innerH));
  cross.style.opacity = "0";
  svg.append(cross);

  const readout = el("div", "readout");
  readout.hidden = true;
  host.append(svg, readout);

  const onMove = (event) => {
    const box = svg.getBoundingClientRect();
    const px = event.clientX - box.left;
    const t = from + ((px - pad.left) / innerW) * span;
    let best = null;
    for (let i = 0; i < data.at.length; i++) {
      if (isOffline(data, i)) continue;
      const at = data.at[i];
      if (at < from || at > to) continue;
      if (best === null || Math.abs(at - t) < Math.abs(best - t)) best = at;
    }
    if (best === null) return;
    const i = data.at.indexOf(best);
    const v = series[i];
    const second = overlay ? overlay.values[i] : null;
    const bx = x(best);
    cross.setAttribute("x1", String(bx));
    cross.setAttribute("x2", String(bx));
    cross.style.opacity = "1";
    readout.hidden = false;
    const first = v === null || v === undefined ? "no data" : v;
    const other = second === null || second === undefined ? "no data" : second;
    readout.textContent = clock(best, true, span > 2 * 86400) + " · " + first + " open" +
      (overlay ? ", " + other + " in a port" : "");
    const left = Math.min(Math.max(8, bx - 46), width - 110);
    readout.style.left = left + "px";
  };

  svg.addEventListener("mousemove", onMove);
  svg.addEventListener("mouseleave", () => {
    cross.style.opacity = "0";
    readout.hidden = true;
  });
  svg.addEventListener("wheel", (event) => {
    event.preventDefault();
    zoomAt(event, svg);
  }, { passive: false });

  host.append(svg);
  return svg;
}

function zoomAt(event, svg) {
  const box = svg.getBoundingClientRect();
  const fraction = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
  const anchor = STATE.from + (STATE.to - STATE.from) * fraction;
  const factor = event.deltaY > 0 ? 1.25 : 0.8;
  setWindow(anchor - (anchor - STATE.from) * factor, anchor + (STATE.to - anchor) * factor);
}

function setWindow(from, to) {
  const min = STATE.min;
  const max = STATE.max;
  let span = to - from;
  if (span < MIN_SPAN) span = MIN_SPAN;
  if (span > max - min) span = max - min;

  let start = from;
  if (start < min) start = min;
  if (start + span > max) start = max - span;
  STATE.from = Math.round(start);
  STATE.to = Math.round(start + span);
  render();
}

function attachPan(svg) {
  let dragging = false;
  let lastX = 0;
  svg.style.cursor = "grab";
  svg.addEventListener("mousedown", (event) => {
    dragging = true;
    lastX = event.clientX;
    svg.style.cursor = "grabbing";
  });
  window.addEventListener("mouseup", () => {
    dragging = false;
    svg.style.cursor = "grab";
  });
  svg.addEventListener("mousemove", (event) => {
    if (!dragging) return;
    const span = STATE.to - STATE.from;
    const box = svg.getBoundingClientRect();
    const shift = ((event.clientX - lastX) / box.width) * span;
    lastX = event.clientX;
    setWindow(STATE.from - shift, STATE.to - shift);
  });
}

function render() {
  const data = STATE.data;
  if (!data) return;

  const onlineHost = document.getElementById("plot-online");
  const online = drawPlot(onlineHost, data.online, COLOURS[0], {
    height: 170, fill: true, label: "launchers open, and players in a port, over time",
    overlay: { values: data.playing, colour: "#F7A8C4" },
  });
  if (online) attachPan(online);

  const values = [];
  for (let i = 0; i < data.at.length; i++) {
    const t = data.at[i];
    if (t >= STATE.from && t <= STATE.to && !isOffline(data, i)) values.push(data.online[i]);
  }
  const seen = values.length;
  const peak = values.length ? Math.max(...values) : 0;
  const mean = values.length ? (values.reduce((a, b) => a + b, 0) / values.length).toFixed(1) : "0";
  document.getElementById("online-summary").textContent = peak > 0
    ? `peak ${peak} · mean ${mean} over ${seen} points`
    : "no data in this window";

  const played = [];
  let customPeak = 0;
  for (let i = 0; i < data.at.length; i++) {
    const t = data.at[i];
    if (t < STATE.from || t > STATE.to || isOffline(data, i)) continue;
    if (data.playing[i] !== null) played.push(data.playing[i]);
    if (data.custom && data.custom[i] !== null) {
      customPeak = Math.max(customPeak, data.custom[i]);
    }
  }
  const openPeak = document.getElementById("peak-open");
  const playPeak = document.getElementById("peak-play");
  if (openPeak) openPeak.textContent = peak ? String(peak) : "—";
  if (playPeak) playPeak.textContent = played.length ? String(Math.max(...played)) : "—";
  if (customPeak) {
    document.getElementById("online-summary").textContent += ` · ${customPeak} peak on custom runners`;
  }

  const host = document.getElementById("plots");
  host.replaceChildren();
  if (!data.ports.length) {
    host.append(el("p", "note", "No port has had anyone in it yet. Charts appear as soon as someone runs one."));
  }
  // Busiest first: the ports with the most players inside them right now, then the ones that
  // have been up the most. The live count comes from the board, the history is the fallback.
  const nowFor = (port) => {
    const live = STATE.live && STATE.live.get(port.id);
    if (live !== undefined) return live;
    for (let i = port.playing.length - 1; i >= 0; i -= 1) {
      if (!isOffline(STATE.data, i) && port.playing[i] !== null && port.playing[i] !== undefined) {
        return port.playing[i];
      }
    }
    return 0;
  };
  const ordered = [...data.ports].sort((a, b) =>
    nowFor(b) - nowFor(a)
    || (b.uptime ?? 0) - (a.uptime ?? 0)
    || String(a.name || a.id).localeCompare(String(b.name || b.id)));

  // Every port plot shares one y-axis so the charts can be compared: the highest count in the
  // window, not each port's own peak. A port with 60 players sets 60 for every port's graph.
  let portTop = 1;
  for (const port of data.ports) {
    for (let i = 0; i < data.at.length; i++) {
      const t = data.at[i];
      if (t < STATE.from || t > STATE.to || isOffline(data, i)) continue;
      const v = port.playing[i];
      if (v !== null && v !== undefined) portTop = Math.max(portTop, v);
    }
  }

  ordered.forEach((port, index) => {
    const colour = COLOURS[index % COLOURS.length];
    const card = el("div", "panel plot-card");
    const head = el("div", "chart-title");
    const title = el("h2");
    title.append(el("span", "swatch"), document.createTextNode(port.name || port.id));
    title.querySelector(".swatch").style.background = colour;
    if (port.custom) {
      const badge = el("span", "badge soon", "custom");
      badge.title = "A runner somebody made up: not checked by the board";
      title.append(badge);
    }
    const inside = nowFor(port);
    const uptime = port.uptime === null ? "no data" : Math.round(port.uptime * 100) + "% uptime";
    head.append(title, el("span", "note", `${inside} in it now · ${uptime}`));
    card.append(head);
    const plot = el("div", "plot");
    card.append(plot);
    host.append(card);
    const svg = drawPlot(plot, port.playing, colour, {
      label: (port.name || port.id) + " players over time",
      top: portTop,
    });
    if (svg) attachPan(svg);
  });

  const spanLabel = labelFor(STATE.to - STATE.from);
  document.getElementById("range-note").textContent = STATE.preset === "full"
    ? `all recorded data (${spanLabel}), one point every fifteen minutes`
    : `the last ${spanLabel}, one point every fifteen minutes`;
}

function labelFor(seconds) {
  const hours = seconds / 3600;
  if (hours <= 7) return hours <= 1.5 ? Math.round(seconds / 60) + " minutes" : Math.round(hours) + " hours";
  if (hours <= 48) return Math.round(hours) + " hours";
  return Math.round(hours / 24) + " days";
}

function setPreset(range) {
  const full = range === "full";
  STATE.preset = full ? "full" : Number(range);
  for (const button of document.querySelectorAll("[data-range]")) {
    button.setAttribute("aria-pressed", String(button.dataset.range) === String(range));
  }
  if (full) {
    setWindow(STATE.min, STATE.max);
  } else {
    const end = STATE.max;
    setWindow(end - Number(STATE.preset) * 3600, end);
  }
}

async function main() {
  let data;
  try {
    data = await get("/api/history?full=1");
    try {
      const board = await get("/api/board");
      STATE.live = new Map((board.ports || []).map((port) => [port.id, Number(port.playing) || 0]));
    } catch {
      STATE.live = null;
    }
  } catch {
    document.getElementById("plot-online").append(el("p", "note", "The history cannot be reached right now."));
    document.getElementById("plots").replaceChildren();
    return;
  }

  STATE.data = data;
  STATE.min = data.at[0];
  STATE.max = data.at[data.at.length - 1];
  STATE.preset = 24;
  setPreset(24);

  for (const button of document.querySelectorAll("[data-range]")) {
    button.addEventListener("click", () =>
      setPreset(button.dataset.range === "full" ? "full" : Number(button.dataset.range)));
  }

  let resizeTimer = null;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(render, 150);
  });
}

main();
