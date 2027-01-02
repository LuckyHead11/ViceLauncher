/* What every page of the Vice Board shares: reading the numbers, writing them, and drawing them. */
"use strict";

const VB = (() => {
  /* Another board can only be named while working on the site: a shared link must never change
     where the numbers, or the download addresses, come from. */
  const local = /^(localhost|127\.0\.0\.1)$/.test(location.hostname);
  const API = (local && new URLSearchParams(location.search).get("api")) || "https://vice.kirbybirdies.com";
  const VERDICTS = ["Broken", "Poor", "Playable", "Good", "Great"];
  const ISSUES = {
    crash: "Crashes", fps: "Very low fps", stutter: "Stutter", black: "Black screen",
    missing: "Missing faces", stretched: "Stretched shapes", lighting: "Lighting",
    audio: "Audio", controller: "Controller", loading: "Stuck loading",
  };
  const STAGES = { menu: "Menu only", prologue: "Prologue", ingame: "In the game", mission: "Missions" };
  /* A fixed order, so a port keeps its colour while others are added or taken away. */
  const COLOURS = ["#7B5CFF", "#F2508C", "#C08A2E", "#2F9E8F", "#5B8DEF"];
  const LANGUAGE = VB_LANGUAGE.code;
  const SVG = "http://www.w3.org/2000/svg";

  /* ------------------------------------------------------------ building */

  function el(tag, cls, ...kids) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    for (const kid of kids) if (kid !== null && kid !== undefined) node.append(kid);
    return node;
  }
  function svg(tag, attrs, text) {
    const node = document.createElementNS(SVG, tag);
    for (const key in attrs) node.setAttribute(key, attrs[key]);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  const $ = (id) => document.getElementById(id);
  function put(id, text) {
    const node = $(id);
    if (node) node.textContent = text;
  }
  function link(href, text, cls) {
    const a = el("a", cls, text);
    a.href = href;
    return a;
  }

  /* ------------------------------------------------------------- reading */

  const held = new Map();
  function get(path, fresh) {
    if (!fresh && held.has(path)) return held.get(path);
    const stop = new AbortController();
    const timer = setTimeout(() => stop.abort(), 15000);
    const job = fetch(API + path, { signal: stop.signal, mode: "cors" })
      .then((res) => {
        if (!res.ok) throw new Error("HTTP " + res.status);
        return res.json();
      })
      .finally(() => clearTimeout(timer));
    held.set(path, job);
    job.catch(() => held.delete(path));
    return job;
  }

  /* Read the page's figures again after every new point, which the board writes every five minutes.
     A hidden tab waits and catches up when it is looked at; nothing moves under a drag or the keyboard. */
  const IN_USE = ".stage:active, main :is(.stage, a, button):focus-visible";
  function every(run) {
    const late = 45000 + Math.random() * 45000;
    const point = () => Math.floor((Date.now() - late) / 300000);
    let done = point(), busy = false;
    const tick = async () => {
      if (busy || document.hidden || done === point() || document.querySelector(IN_USE)) return;
      busy = true;
      done = point();
      held.clear();
      try { await run(); await strip(); } catch (error) { console.warn("Vice Board:", error.message); }
      busy = false;
    };
    setInterval(tick, 20000);
    document.addEventListener("visibilitychange", tick);
  }

  /* ------------------------------------------------------------- writing */

  const has = (v) => v !== null && v !== undefined && v !== "" && !Number.isNaN(v);
  const n = (v, digits) => has(v)
    ? Number(v).toLocaleString(LANGUAGE, { maximumFractionDigits: digits ?? 0 }) : "–";
  const one = (v) => has(v) ? Number(v).toFixed(1) : "–";
  const plural = (count, word, many) => n(count) + " " + (count === 1 ? word : many || word + "s");
  function big(v) {
    if (!has(v)) return "–";
    if (v >= 1e6) return (v / 1e6).toFixed(1) + "M";
    return n(v);
  }
  function size(bytes) {
    if (!bytes) return "–";
    return bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + " GB" : Math.round(bytes / 1e6) + " MB";
  }
  function span(seconds) {
    if (!has(seconds)) return "–";
    const minutes = Math.round(seconds / 60);
    if (seconds < 60) return Math.round(seconds) + " s";
    if (minutes < 60) return minutes + " min";
    const rest = minutes % 60;
    return Math.floor(minutes / 60) + " h" + (rest ? " " + rest + " min" : "");
  }
  function ago(epoch) {
    if (!epoch) return "–";
    const minutes = Math.max(0, Math.floor((Date.now() / 1000 - epoch) / 60));
    if (minutes < 2) return "just now";
    if (minutes < 60) return minutes + " min ago";
    const hours = Math.floor(minutes / 60);
    if (hours < 24) return hours + " h ago";
    const days = Math.floor(hours / 24);
    if (days === 1) return "yesterday";
    return days < 14 ? days + " days ago" : date(epoch);
  }
  const date = (epoch) => new Date(epoch * 1000).toLocaleDateString(LANGUAGE, { month: "short", day: "numeric" });
  const clock = (epoch) => new Date(epoch * 1000).toLocaleTimeString(LANGUAGE, { hour: "2-digit", minute: "2-digit" });
  const stamp = (epoch) => date(epoch) + ", " + clock(epoch);
  /* A day bucket is a UTC day: shown as that day, whatever the reader's clock says. */
  const day = (text, long) => new Date(text + "T12:00:00Z").toLocaleDateString(LANGUAGE,
    long ? { weekday: "short", month: "short", day: "numeric", timeZone: "UTC" }
      : { month: "short", day: "numeric", timeZone: "UTC" });

  function gpu(name) {
    return String(name || "").replace(/^(NVIDIA|AMD|Intel(\(R\))?)\s+/i, "")
      .replace(/^(Arc.*?)\s+Graphics$/i, "$1").replace(/^(GeForce|Radeon)\s+(?=[A-Z]*\s?\d|RX|RTX|GTX|Pro)/i, "")
      .replace(/\((R|TM)\)/gi, "").replace(/\s*\/\s*/g, " / ").replace(/\s+/g, " ").trim();
  }
  function cpu(name) {
    return String(name || "").replace(/\((R|TM)\)/gi, "").replace(/^\d+th Gen\s+/i, "")
      .replace(/^(AMD|Intel)\s+/i, "").replace(/\s+(\d+|[a-z]+)-Core Processor.*$/i, "").replace(/\s+with Radeon.*$/i, "")
      .replace(/\s+(CPU\s*)?@.*$/i, "").replace(/\s+w\/.*$/i, "").replace(/^ARMv8.*Qualcomm.*$/i, "Snapdragon").replace(/^Snapdragon\(?.*?(X\w*).*$/i, "Snapdragon $1").replace(/\s+/g, " ").trim();
  }
  /* 31 GB is a 32 GB machine with some of it set aside. */
  const RAM = [4, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256];
  const ram = (gb) => gb ? RAM.find((s) => s >= gb) || gb : null;
  /* Every model a card name can mean: Linux names a whole group of cards at once. */
  function models(name) {
    const text = gpu(name).toLowerCase().replace(/\blaptop gpu\b/, "laptop").replace(/^radeon\s+/, "");
    const lead = (text.match(/^(rtx|gtx|rx|arc)\b/) || [""])[0];
    return text.replace(lead, "").split(" / ").map((part) => (lead + " " + part.trim()).trim());
  }
  function series(name) {
    const model = models(name)[0] || "";
    const chip = model.match(/^apple (m\d+)/);
    if (chip) return "Apple " + chip[1].toUpperCase();
    const hit = model.match(/^(rtx|gtx|rx)\s*(\d+)/);
    if (!hit) return model.startsWith("arc") ? "Arc" : "";
    return hit[1].toUpperCase() + " " + hit[2].slice(0, -2) + (hit[1] === "rx" ? "00" : "");
  }

  /* ------------------------------------------------------- small pieces */

  function osName(os) {
    return os === "windows" ? "Windows" : os === "linux" ? "Linux" : os === "macos" ? "Mac" : "Unknown";
  }
  function rating(value, count) {
    const box = el("span", "rating");
    if (!value) {
      box.append(el("span", "none", "None this week"));
      return box;
    }
    const bar = el("i");
    bar.style.setProperty("--w", (value / 5) * 100 + "%");
    box.append(bar, el("b", "", one(value)));
    box.title = one(value) + " of 5, " + VERDICTS[Math.max(0, Math.min(4, Math.round(value) - 1))]
      + (count ? ", from " + plural(count, "review") : "");
    return box;
  }
  function empty(host, text) {
    host.replaceChildren(el("p", "empty", text));
  }
  /* A flat line of zeros says nothing, so it is drawn as a blurred stand-in with a label. */
  function noData(host, height, text) {
    host.classList.add("plot");
    const box = el("div", "nodata");
    box.style.height = (height || 160) + "px";
    const art = svg("svg", { viewBox: "0 0 300 80", preserveAspectRatio: "none", "aria-hidden": "true" });
    art.append(svg("path", { d: "M0 62C30 58 44 30 78 34s40 28 74 18 40-38 72-30 44 26 76 14V80H0Z", fill: "#7B5CFF" }));
    box.append(art, el("span", "", text || "No data"));
    host.replaceChildren(box);
  }
  function spark(values, width, height, label) {
    const w = width || 88, h = height || 24;
    const clean = (values || []).map((v) => has(v) ? v : null);
    const top = Math.max(0, ...clean.filter(has));
    if (!top) return el("span", "none", "–");
    const art = svg("svg", { class: "spark", width: w, height: h, viewBox: `0 0 ${w} ${h}`, role: "img" });
    let path = "", first = null, last = null;
    clean.forEach((v, i) => {
      if (v === null) return;
      const x = 1 + (i / Math.max(1, clean.length - 1)) * (w - 5);
      const y = h - 2 - (v / top) * (h - 6);
      path += (path ? "L" : "M") + x.toFixed(1) + " " + y.toFixed(1);
      if (!first) first = x;
      last = [x, y];
    });
    art.append(svg("path", { d: path + `L${last[0]} ${h}L${first} ${h}Z`, class: "spark-fill" }),
      svg("path", { d: path, class: "spark-line" }),
      svg("circle", { cx: last[0], cy: last[1], r: 2.2, class: "spark-end" }),
      svg("title", {}, label || "Highest " + n(top, 1)));
    return art;
  }
  /* Ranked bars: one colour, because the length already says which is bigger. */
  function bars(host, rows, options) {
    const o = options || {};
    host.replaceChildren();
    if (!rows || !rows.length) return empty(host, o.empty || "Nothing reported yet.");
    const most = Math.max(...rows.map((r) => r.value), 0) || 1;
    const list = el("div", "bars");
    for (const row of rows) {
      const line = el(row.href ? "a" : "div", "bar-row");
      if (row.href) line.href = row.href;
      const fill = el("i");
      fill.style.width = Math.max(row.value ? 1.5 : 0, (row.value / most) * 100) + "%";
      line.append(el("span", "bar-label", row.label), el("span", "bar-track", fill),
        el("span", "bar-value", row.text ?? n(row.value)));
      line.title = row.title || row.label + ": " + (row.text ?? n(row.value));
      list.append(line);
    }
    host.append(list);
  }

  /* The most used mods as bars: players once enough launchers report them, testers until then. */
  const KINDS = { fun: "Fun", other: "Other", menus: "Menus and trainers", hooks: "Script hooks", multiplayer: "Multiplayer", fixes: "Fixes", graphics: "Graphics" };
  const modKind = (k) => KINDS[k] || k[0].toUpperCase() + k.slice(1);
  function mods(host, note, got, port) {
    const rows = got.mods.map((m) => ({ m, at: port ? m.builds.find((b) => b.id === port) : m })).filter((r) => r.at);
    const by = !port ? got.by : rows.reduce((t, r) => t + r.at.players, 0) >= 20 ? "players" : "n";
    note.textContent = by === "players" ? "Players who had it on, in the last 30 days." : "By reports from PortWatch's testers.";
    const top = rows.filter((r) => r.at[by]).sort((a, b) => b.at[by] - a.at[by] || b.m.stars - a.m.stars).slice(0, 7);
    bars(host, top.map(({ m, at }) => ({ label: m.name, value: at[by], href: m.url,
      title: `${m.name}: ` + (by === "players" ? plural(at.players, "player") : `${plural(at.n, "report")}, ${at.yes} say it works`) + (m.about ? ". " + m.about : "") })),
      { empty: "No mod has been reported here yet." });
    return top.length;
  }

  /* ------------------------------------------------------------- tables */

  /* What the reader chose on a table or under a chart, kept when it is drawn again. */
  const sorted = new WeakMap(), opened = new WeakMap(), watched = new WeakMap();
  function table(host, options) {
    const state = Object.assign({ key: options.sort?.key, dir: options.sort?.dir || -1, all: false }, sorted.get(host), { rows: options.rows || [] });
    const keep = (choice) => sorted.set(host, Object.assign(sorted.get(host) || {}, choice));
    const wrap = el("div", "table-wrap");
    const more = el("button", "btn more");
    more.type = "button";
    more.onclick = () => { state.all = !state.all; keep({ all: state.all }); draw(); };
    host.replaceChildren(wrap, more);

    function value(col, row) {
      const v = col.get ? col.get(row) : row[col.key];
      return v;
    }
    function draw() {
      const grid = el("table", "data");
      const head = el("tr");
      for (const col of options.cols) {
        const cell = el("th", (col.num ? "num " : "") + (col.low ? "low" : ""));
        cell.scope = "col";
        if (col.sort === false) cell.append(col.label);
        else {
          const on = state.key === col.key;
          const button = el("button", on ? "on" : "", col.label);
          button.type = "button";
          if (col.about) button.title = col.about;
          button.append(el("span", "arrow", on ? (state.dir < 0 ? "▾" : "▴") : ""));
          button.onclick = () => {
            state.dir = on ? -state.dir : (col.num ? -1 : 1);
            state.key = col.key;
            keep({ key: state.key, dir: state.dir });
            draw();
            wrap.querySelector("th button.on")?.focus();
          };
          cell.setAttribute("aria-sort", on ? (state.dir < 0 ? "descending" : "ascending") : "none");
          cell.append(button);
        }
        head.append(cell);
      }
      grid.append(el("thead", "", head));

      const col = options.cols.find((c) => c.key === state.key);
      const rows = state.rows.slice();
      if (col) rows.sort((a, b) => {
        const x = value(col, a), y = value(col, b);
        if (!has(x) || !has(y)) return has(x) ? -1 : has(y) ? 1 : 0;   // a gap goes last either way
        return state.dir * (typeof x === "string" ? x.localeCompare(y) : x - y);
      });
      const limit = options.limit && !state.all ? options.limit : rows.length;
      const body = el("tbody");
      for (const row of rows.slice(0, limit)) {
        const line = el("tr");
        for (const c of options.cols) {
          const cell = el("td", (c.num ? "num " : "") + (c.low ? "low" : ""));
          const v = value(c, row);
          const shown = c.cell ? c.cell(row, v) : c.num ? n(v, 1) : v;
          cell.append(has(shown) ? shown : "–");
          line.append(cell);
        }
        if (options.click) {
          line.className = "click";
          line.onclick = (event) => { if (!event.target.closest("a,button")) options.click(row); };
        }
        body.append(line);
      }
      if (!rows.length) {
        const cell = el("td", "empty", options.empty || "Nothing here yet.");
        cell.colSpan = options.cols.length;
        body.append(el("tr", "", cell));
      }
      grid.append(body);
      wrap.replaceChildren(grid);
      more.hidden = !options.limit || rows.length <= options.limit;
      more.textContent = state.all ? "Show fewer" : "Show all " + n(rows.length);
    }
    draw();
    return { set(rows) { state.rows = rows; draw(); } };
  }

  /* ------------------------------------------------------------- charts */

  function ticks(top, count) {
    const raw = Math.max(1e-9, top) / (count || 3);
    const power = Math.pow(10, Math.floor(Math.log10(raw)));
    const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= raw);
    const out = [];
    for (let v = 0; v < top + step * 0.999; v += step) out.push(+v.toFixed(6));
    return out;
  }
  function numbers(host, head, rows) {
    /* The same figures as a table, for anyone the drawing does not work for. */
    const box = el("details", "numbers", el("summary", "", "Show the numbers"));
    box.addEventListener("toggle", () => {
      if (box.isConnected) opened.set(host, box.open);
      if (!box.open || box.querySelector("table")) return;
      const top = el("tr", "", ...head.map((h, i) => el("th", i ? "num" : "", h)));
      const body = el("tbody");
      for (const row of rows()) body.append(el("tr", "", ...row.map((v, i) => el("td", i ? "num" : "", String(v)))));
      box.append(el("div", "table-wrap tall", el("table", "data", el("thead", "", top), body)));
    });
    host.append(box);
    if (opened.get(host)) box.open = true;
  }
  function legend(list) {
    const box = el("div", "legend");
    for (const s of list) {
      const key = el("i");
      key.style.background = s.colour;
      box.append(el("span", "", key, s.name, s.note ? el("b", "", s.note) : null));
    }
    return box;
  }
  function redraw(host, draw) {
    let width = 0;
    watched.get(host)?.disconnect();
    const watch = new ResizeObserver(() => {
      if (host.clientWidth && Math.abs(host.clientWidth - width) > 1) {
        width = host.clientWidth;
        draw();
      }
    });
    watched.set(host, watch);
    watch.observe(host);
  }
  function tipAt(tip, x, width, lines) {
    tip.replaceChildren(...lines);
    tip.hidden = false;
    const flip = x > width / 2;
    tip.style.left = flip ? "auto" : x + 12 + "px";
    tip.style.right = flip ? width - x + 12 + "px" : "auto";
  }
  function tipLine(colour, name, value) {
    const key = el("i");
    key.style.background = colour;
    return el("span", "tip-line", key, name, el("b", "", value));
  }

  const STEPS = [900, 1800, 3600, 10800, 21600, 43200, 86400, 172800, 432000, 864000];
  /* Lines over time. A slot with nothing recorded is bridged, and says so when pointed at.
     Dragging across the plot zooms; every chart in the same group follows. */
  function lines(host, options) {
    const o = Object.assign({ height: 220, unit: "", digits: 0, legend: true, table: true }, options);
    const times = o.times;
    const all = o.series.filter((s) => s.values.some((v) => v > 0));
    host.classList.add("plot");
    if (!all.length || times.length < 2) return noData(host, o.height, o.nothing);
    const group = o.group || { charts: [] };
    if (!group.from) { group.from = times[0]; group.to = times[times.length - 1]; }
    const stage = el("div", "stage");
    stage.tabIndex = 0;
    stage.setAttribute("role", "img");
    stage.setAttribute("aria-label", o.label + ". Left and right arrow keys read each point.");
    const tip = el("div", "tip");
    tip.hidden = true;
    host.replaceChildren();
    if (o.legend && all.length > 1) host.append(legend(all));
    host.append(stage);
    const when = o.when || ((t) => stamp(t));
    if (o.table) numbers(host, ["Time", ...all.map((s) => s.name)], () => times.map((t, i) =>
      [when(t), ...all.map((s) => has(s.values[i]) ? n(s.values[i], o.digits) : "–")]).reverse());

    let geo = null, hover = -1, drag = null;
    /* `marks` are moments to point out, as { at, label }; the list may be filled in later. */
    const pad = { l: o.bare ? 0 : 36, r: o.bare ? 0 : 10, t: o.marks ? 26 : 10, b: o.axis === false ? 4 : 22 };

    function draw() {
      const w = stage.clientWidth || host.clientWidth, h = o.height;
      if (!w) return;
      const from = group.from, to = group.to;
      let a = times.findIndex((t) => t >= from), b = times.length - 1;
      while (b > 0 && times[b] > to) b--;
      if (a < 0) a = 0;
      a = Math.max(0, a - 1); b = Math.min(times.length - 1, b + 1);
      let top = 0;
      for (const s of all) for (let i = a; i <= b; i++) if (s.values[i] > top) top = s.values[i];
      const marks = ticks(top || 1, h < 130 ? 2 : 4);
      const high = marks[marks.length - 1];
      const X = (t) => pad.l + ((t - from) / (to - from || 1)) * (w - pad.l - pad.r);
      const Y = (v) => h - pad.b - (v / high) * (h - pad.t - pad.b);
      const art = svg("svg", { width: w, height: h, "aria-hidden": "true" });
      const id = "c" + Math.random().toString(36).slice(2, 8);
      const defs = svg("defs", {});
      const clip = svg("clipPath", { id: id + "k" });
      clip.append(svg("rect", { x: pad.l, y: 0, width: Math.max(0, w - pad.l - pad.r), height: h }));
      defs.append(clip);
      if (o.sunset) {
        const g = svg("linearGradient", { id: id + "s", x1: 0, x2: 0, y1: 0, y2: 1 });
        for (const [at, colour, alpha] of [[0, "#7B5CFF", 0.85], [0.45, "#C64BC8", 0.6], [0.75, "#F2508C", 0.42], [1, "#F6C67C", 0.3]])
          g.append(svg("stop", { offset: at, "stop-color": colour, "stop-opacity": alpha }));
        defs.append(g);
      }
      art.append(defs);
      if (!o.bare) for (const v of marks) {
        art.append(svg("line", { x1: pad.l, x2: w - pad.r, y1: Y(v), y2: Y(v), class: "grid" }),
          svg("text", { x: pad.l - 8, y: Y(v) + 4, "text-anchor": "end" }, n(v, 1)));
      }
      if (o.axis !== false) {
        const room = Math.max(2, Math.floor((w - pad.l - pad.r) / 84));
        if (o.seconds) {
          for (const v of ticks((to - from) / 60, room)) {
            const t = from + v * 60;
            if (t <= to) art.append(svg("text", { x: X(t), y: h - 5, "text-anchor": v ? "middle" : "start" }, n(v) + " min"));
          }
        } else {
          const step = STEPS.find((s) => (to - from) / s <= room) || 864000;
          const shift = new Date(from * 1000).getTimezoneOffset() * 60;
          for (let t = Math.ceil((from - shift) / step) * step + shift; t <= to; t += step) {
            const x = X(t);
            if (x < pad.l + 14 || x > w - 26) continue;
            art.append(svg("text", { x, y: h - 5, "text-anchor": "middle" }, step >= 86400 || new Date(t * 1000).getHours() + new Date(t * 1000).getMinutes() === 0 ? date(t) : clock(t)));
          }
        }
      }
      let free = 0;
      const markers = [
        ...(o.marks || []).map((mark) => ({ at: mark.at, label: mark.label, gap: false })),
        ...(o.placeholders || []).map((gap) => ({ at: gap.at, label: gap.label, gap: true })),
      ].sort((a, b) => a.at - b.at);
      for (const mark of markers) {
        if (mark.at < from || mark.at > to) continue;
        const x = X(mark.at), half = mark.label.length * 3.5 + 3;
        art.append(svg("line", { x1: x, x2: x, y1: pad.t - 6, y2: h - pad.b, class: mark.gap ? "gap-mark" : "mark" }));
        const middle = Math.min(x, w - half);
        if (middle - half < free) continue;
        free = middle + half;
        art.append(svg("text", { x: middle, y: 14, "text-anchor": "middle", class: mark.gap ? "gap-name" : "mark-name" }, mark.label));
      }
      const plot = svg("g", { "clip-path": `url(#${id}k)` });
      all.forEach((s, k) => {
        let d = "", x0 = null, x1 = null;
        for (let i = a; i <= b; i++) {
          if (!has(s.values[i])) continue;
          const x = X(times[i]);
          d += (d ? "L" : "M") + x.toFixed(1) + " " + Y(s.values[i]).toFixed(1);
          if (x0 === null) x0 = x;
          x1 = x;
        }
        if (!d) return;
        if (o.sunset ? k === 0 : all.length === 1)
          plot.append(svg("path", { d: d + `L${x1} ${Y(0)}L${x0} ${Y(0)}Z`, fill: o.sunset ? `url(#${id}s)` : s.colour, "fill-opacity": o.sunset ? 1 : 0.14 }));
        plot.append(svg("path", { d, class: "line", stroke: s.colour }));
      });
      art.append(plot);
      const over = svg("g", {});
      art.append(over);
      geo = { X, Y, over, w, h, a, b, from, to };
      stage.replaceChildren(art, tip);
      stage.style.height = h + "px";
      if (hover >= 0) show(hover);
    }
    function nearest(x) {
      const t = geo.from + ((x - pad.l) / (geo.w - pad.l - pad.r)) * (geo.to - geo.from);
      let lo = geo.a, hi = geo.b;
      while (hi - lo > 1) { const mid = (lo + hi) >> 1; if (times[mid] < t) lo = mid; else hi = mid; }
      return t - times[lo] < times[hi] - t ? lo : hi;
    }
    function show(i) {
      hover = i;
      geo.over.replaceChildren();
      if (i < 0) { tip.hidden = true; return; }
      const x = geo.X(times[i]);
      geo.over.append(svg("line", { x1: x, x2: x, y1: pad.t, y2: geo.h - pad.b, class: "cross" }));
      const rows = [el("span", "tip-head", when(times[i]))];
      let any = false;
      for (const s of all) {
        if (!has(s.values[i])) continue;
        any = true;
        geo.over.append(svg("circle", { cx: x, cy: geo.Y(s.values[i]), r: 4, fill: s.colour, class: "dot" }));
        rows.push(tipLine(s.colour, s.name, n(s.values[i], o.digits) + o.unit));
      }
      if (!any) rows.push(el("span", "tip-line", "Not recorded"));
      for (const gap of o.placeholders || [])
        if (gap.at === times[i]) rows.push(el("span", "tip-line", gap.text));
      for (const mark of o.marks || [])
        if (mark.at >= geo.from && mark.at <= geo.to && Math.abs(geo.X(mark.at) - x) < 7) rows.push(el("span", "tip-line", `ViceLauncher ${mark.label} came out`));
      tipAt(tip, x, geo.w, rows);
    }
    const local = (event) => event.clientX - stage.getBoundingClientRect().left;
    stage.addEventListener("pointermove", (event) => {
      if (!geo) return;
      const x = local(event);
      show(nearest(x));
      if (drag !== null && Math.abs(x - drag) > 6) {
        tip.hidden = true;
        geo.over.replaceChildren(svg("rect", { x: Math.min(x, drag), y: pad.t, width: Math.abs(x - drag), height: geo.h - pad.t - pad.b, class: "pick" }));
      }
    });
    stage.addEventListener("pointerleave", () => { drag = null; if (geo) show(-1); });
    stage.addEventListener("focus", () => { if (geo && stage.matches(":focus-visible")) show(geo.b); });
    stage.addEventListener("blur", () => { if (geo) show(-1); });
    stage.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      const next = (hover < 0 ? geo.b : hover) + (event.key === "ArrowLeft" ? -1 : 1);
      show(Math.max(geo.a, Math.min(geo.b, next)));
    });
    if (o.zoom) {
      stage.classList.add("zoomable");
      stage.addEventListener("pointerdown", (event) => { if (event.pointerType === "mouse" && event.button === 0) { drag = local(event); event.preventDefault(); } });
      stage.addEventListener("pointerup", (event) => {
        const x = local(event), start = drag;
        drag = null;
        if (start === null || Math.abs(x - start) < 12) return;
        const at = (px) => geo.from + ((px - pad.l) / (geo.w - pad.l - pad.r)) * (geo.to - geo.from);
        const from = Math.max(times[0], at(Math.min(x, start))), to = Math.min(times[times.length - 1], at(Math.max(x, start)));
        if (to - from >= (o.seconds ? 30 : 3600)) zoom(group, from, to);
      });
    }
    group.charts.push(() => { hover = -1; tip.hidden = true; draw(); });
    draw();
    redraw(host, draw);
  }
  function zoom(group, from, to) {
    group.from = from;
    group.to = to;
    for (const draw of group.charts) draw();
    if (group.changed) group.changed(from, to);
  }

  /* The same stretch once new points are in: an end at the newest point moves along with it. */
  function follow(group, before, times) {
    const last = before[before.length - 1], next = times[times.length - 1];
    if (group.to >= last) {
      group.from = group.from <= before[0] ? times[0] : group.from + next - last;
      group.to = next;
    }
    group.from = Math.max(times[0], group.from);
    group.charts.length = 0;
  }

  /* Columns by day or by group, stacked when there is more than one series. */
  function columns(host, options) {
    const o = Object.assign({ height: 200, unit: "", digits: 0, first: "Day" }, options);
    host.classList.add("plot");
    const sums = o.labels.map((_, i) => o.series.reduce((t, s) => t + (s.values[i] || 0), 0));
    if (!sums.some((v) => v > 0)) return noData(host, o.height, o.nothing);
    const stage = el("div", "stage");
    stage.tabIndex = 0;
    stage.setAttribute("role", "img");
    stage.setAttribute("aria-label", o.label + ". Left and right arrow keys read each column.");
    const tip = el("div", "tip");
    tip.hidden = true;
    host.replaceChildren();
    if (o.series.length > 1) host.append(legend(o.series));
    host.append(stage);
    const long = o.long || o.labels;
    numbers(host, [o.first, ...o.series.map((s) => s.name)], () => o.labels.map((_, i) =>
      [long[i], ...o.series.map((s) => has(s.values[i]) ? n(s.values[i], o.digits) : "–")]));
    let geo = null, hover = -1;
    function draw() {
      const w = stage.clientWidth || host.clientWidth, h = o.height;
      if (!w) return;
      const pad = { l: 36, r: 4, t: 10, b: 22 };
      const marks = ticks(Math.max(...sums), 4), high = marks[marks.length - 1];
      const Y = (v) => h - pad.b - (v / high) * (h - pad.t - pad.b);
      const slot = (w - pad.l - pad.r) / o.labels.length, wide = Math.min(34, Math.max(2, slot - Math.max(2, slot * 0.22)));
      const art = svg("svg", { width: w, height: h, "aria-hidden": "true" });
      for (const v of marks) art.append(svg("line", { x1: pad.l, x2: w - pad.r, y1: Y(v), y2: Y(v), class: "grid" }),
        svg("text", { x: pad.l - 8, y: Y(v) + 4, "text-anchor": "end" }, n(v, 1)));
      const longest = Math.max(...o.labels.map((l) => l.length)) * 6.4 + 12;
      const every = Math.max(1, Math.ceil(longest / slot));
      o.labels.forEach((label, i) => {
        const x = pad.l + slot * i + (slot - wide) / 2;
        const column = svg("g", { class: "column", "data-i": i });
        let base = 0;
        const parts = o.series.map((s, k) => ({ v: s.values[i] || 0, colour: s.colour, k })).filter((p) => p.v > 0);
        parts.forEach((p, k) => {
          const y0 = Y(base), y1 = Y(base + p.v), last = k === parts.length - 1;
          const height = Math.max(1, y0 - y1 - (last ? 0 : 2)), r = last ? Math.min(4, wide / 2, height) : 0;
          const y = y0 - height;
          column.append(svg("path", { d: `M${x} ${y0}V${y + r}Q${x} ${y} ${x + r} ${y}H${x + wide - r}Q${x + wide} ${y} ${x + wide} ${y + r}V${y0}Z`, fill: p.colour }));
          base += p.v;
        });
        art.append(column);
        if ((o.labels.length - 1 - i) % every === 0)
          art.append(svg("text", { x: x + wide / 2, y: h - 5, "text-anchor": "middle" }, label));
      });
      geo = { pad, slot, w, wide };
      stage.replaceChildren(art, tip);
      stage.style.height = h + "px";
    }
    function show(i) {
      hover = i;
      stage.querySelectorAll(".column").forEach((c, k) => c.classList.toggle("dimmed", i >= 0 && k !== i));
      if (i < 0) { tip.hidden = true; return; }
      const rows = [el("span", "tip-head", long[i])];
      for (const s of o.series) rows.push(tipLine(s.colour, s.name, has(s.values[i]) ? n(s.values[i], o.digits) + o.unit : "Not recorded"));
      if (o.series.length > 1) rows.push(el("span", "tip-line", "Together", el("b", "", n(sums[i], o.digits) + o.unit)));
      tipAt(tip, geo.pad.l + geo.slot * (i + 0.5), geo.w, rows);
    }
    stage.addEventListener("pointermove", (event) => {
      if (!geo) return;
      const i = Math.floor((event.clientX - stage.getBoundingClientRect().left - geo.pad.l) / geo.slot);
      show(i >= 0 && i < o.labels.length ? i : -1);
    });
    stage.addEventListener("pointerleave", () => show(-1));
    stage.addEventListener("blur", () => show(-1));
    stage.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      show(Math.max(0, Math.min(o.labels.length - 1, (hover < 0 ? o.labels.length : hover) + (event.key === "ArrowLeft" ? -1 : 1))));
    });
    draw();
    redraw(host, draw);
  }

  /* The usual number of players for each hour of the week, moved to the reader's own time. */
  function week(host, grid, say) {
    host.replaceChildren();
    const most = Math.max(0, ...(grid || []).filter(has));
    if (!most) return noData(host, 170);
    const shift = -Math.round(new Date().getTimezoneOffset() / 60);
    const at = (d, h) => grid[(((d * 24 + h - shift) % 168) + 168) % 168];
    const names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const full = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const hour = (h) => String((h + 24) % 24).padStart(2, "0") + ":00";
    const box = el("div", "week");
    box.setAttribute("role", "img");
    box.setAttribute("aria-label", "Usual number of players by weekday and hour");
    const read = el("p", "week-read");
    let best = [0, 0, -1];
    names.forEach((name, d) => {
      box.append(el("span", "week-day", name));
      for (let h = 0; h < 24; h++) {
        const v = at(d, h);
        if (has(v) && v > best[2]) best = [d, h, v];
        const cell = el("i");
        if (has(v)) cell.style.setProperty("--k", (0.06 + 0.94 * (v / most)).toFixed(3));
        else cell.className = "gap";
        cell.dataset.t = `${full[d]}, ${hour(h)} to ${hour(h + 1)}: ` + (has(v) ? `about ${n(v, v < 10 ? 1 : 0)} playing` : "not recorded");
        cell.title = cell.dataset.t;
        box.append(cell);
      }
    });
    box.append(el("span"));
    for (let h = 0; h < 24; h += 3) box.append(el("span", "week-hour", String(h).padStart(2, "0")));
    const rest = `Busiest: ${full[best[0]]} from ${hour(best[1])}, about ${n(best[2], best[2] < 10 ? 1 : 0)} playing. Times are yours.`;
    read.textContent = rest;
    box.addEventListener("pointerover", (event) => { if (event.target.dataset.t) read.textContent = event.target.dataset.t; });
    box.addEventListener("pointerleave", () => { read.textContent = rest; });
    const key = el("div", "week-key", "0", el("i"), "about " + n(most) + " playing");
    host.append(box, el("div", "week-foot", read, key));
    if (say) say(rest);
  }

  /* ------------------------------------------------------------ reviews */

  function review(item, showPort) {
    const box = el("article", "review");
    const word = VERDICTS[item.verdict - 1] || "";
    const head = el("div", "review-head");
    head.append(el("b", "mark v" + item.verdict, String(item.verdict)), el("span", "word", word));
    if (showPort) head.append(link("port.html?id=" + encodeURIComponent(item.port), item.name || item.port, "review-port"));
    head.append(el("span", "review-when", ago(item.at)));
    const facts = [];
    if (item.fps > 1) facts.push(n(item.fps, 1) + " fps" + (item.resolution ? " at " + item.resolution.replace("x", " × ") : ""));
    if (STAGES[item.reached]) facts.push("Got to: " + STAGES[item.reached].toLowerCase());
    if (item.build) facts.push(String(item.build).slice(0, 18));
    const pc = [gpu(item.gpu), cpu(item.cpu), item.ram_gb ? ram(item.ram_gb) + " GB" : "", osName(item.os)].filter(Boolean).join(", ");
    box.append(head);
    if (facts.length) box.append(el("p", "review-facts", facts.join(" · ")));
    if (item.issues?.length) box.append(el("p", "review-issues", "Trouble with " + item.issues.map((i) => (ISSUES[i] || i).toLowerCase()).join(", ")));
    const machine = el("p", "review-pc", pc);
    machine.title = [item.gpu, item.cpu].filter(Boolean).join(", ");
    box.append(machine);
    return box;
  }

  /* A row of buttons where one is chosen. */
  function choice(id, chosen) {
    const box = $(id);
    box.addEventListener("click", (event) => {
      const button = event.target.closest("button");
      if (!button) return;
      for (const other of box.children) other.setAttribute("aria-pressed", String(other === button));
      chosen(button.dataset.v);
    });
  }
  /* The release file that fits this computer. Phones get none: there is nothing for them. */
  function pickFile(files) {
    const agent = navigator.userAgent;
    const of = (kind) => (files || []).find((f) => f.kind === kind) || null;
    if (/Android|iPhone|iPad|Mobile/i.test(agent)) return { name: "", file: null };
    if (/Windows/i.test(agent)) return { name: "Windows", file: of("installer") };
    /* An iPad calls itself a Mac, but a Mac has no touch screen. */
    if (/Macintosh/i.test(agent)) return navigator.maxTouchPoints > 1 ? { name: "", file: null } : { name: "Mac", file: of("mac") };
    if (/Linux|X11/i.test(agent)) return { name: "Linux", file: of("appimage") };
    return { name: "", file: null };
  }
  /* How the verdicts are spread, from 5 down to 1. */
  function spread(host, verdict, click, on) {
    const total = [1, 2, 3, 4, 5].reduce((t, k) => t + (verdict[k] || 0), 0);
    if (!total) return empty(host, "No reviews this week.");
    const box = el("div", "spread");
    for (const k of [5, 4, 3, 2, 1]) {
      const count = verdict[k] || 0;
      const line = el(click ? "button" : "div");
      const fill = el("i");
      fill.style.width = (count / total) * 100 + "%";
      line.append(el("span", "", VERDICTS[k - 1]), el("span", "bar-track", fill), el("span", "bar-value", n(count) + " · " + Math.round((count / total) * 100) + "%"));
      if (click) {
        line.type = "button";
        line.setAttribute("aria-pressed", String(on === k));
        line.onclick = () => click(on === k ? 0 : k);
      }
      box.append(line);
    }
    host.replaceChildren(box);
  }

  /* ---------------------------------------------------- the strip on top */

  const offline = (h) => h.online.map((v) => !(v > 0));
  async function strip() {
    const board = await get("/api/board");
    put("live-online", n(board.online));
    put("live-playing", n(board.playing));
    put("live-at", "Read " + clock(board.generated_at));
    document.querySelector(".live")?.classList.add("on");
    return board;
  }
  function failed(error) {
    const note = $("offline");
    if (note) note.hidden = false;
    put("live-at", "The board cannot be reached");
    if (error) console.warn("Vice Board:", error.message);
  }

  return { API, VERDICTS, ISSUES, STAGES, COLOURS, el, svg, $, put, link, get, has, n, one, plural, big, size, span, ago, date,
    clock, stamp, day, gpu, cpu, ram, models, series, osName, rating, empty, noData, spark, bars, mods, modKind, table, ticks, legend,
    lines, zoom, follow, every, columns, week, review, offline, strip, failed, choice, pickFile, spread };
})();

document.addEventListener("DOMContentLoaded", () => {
  VB.strip().catch(VB.failed);
  /* On a phone the menu scrolls sideways, so bring the page you are on into it. */
  const here = document.querySelector('nav a[aria-current="page"]');
  if (here) here.parentElement.scrollLeft = here.offsetLeft - 40;
});
