/* The Vice Board's script: read the numbers, draw them, and stay out of the way. */

const API = new URLSearchParams(location.search).get("api") || "https://vice.kirbybirdies.com";

/* What these ports actually do: they run, but badly. Taken from their own issue trackers. */
const ISSUE_WORDS = {
  crash: "crashes", fps: "very low fps", stutter: "stutter", black: "black screen",
  missing: "missing faces", stretched: "stretched shapes", lighting: "lighting",
  audio: "audio", controller: "controller", loading: "stuck loading",
};
const REACHED_WORDS = {
  menu: "menu only", prologue: "prologue", ingame: "in-game", mission: "missions",
};
const VERDICT_WORDS = ["Broken", "Poor", "Playable", "Good", "Great"];
const SORTS = {
  playing: "most people in a port first",
  progress: "furthest along first",
  verdict: "best rated first",
  reviews: "best rated first",
  name: "by name",
};

let lastBoard = null;
const STATE = { sort: "verdict", gpu: "all", q: "" };

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

/* One frame, with a timer behind it: a throttled tab must never leave a bar at zero. */
function soon(fn) {
  requestAnimationFrame(fn);
  setTimeout(fn, 250);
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

function when(epoch) {
  const seconds = Math.max(0, Math.floor(Date.now() / 1000 - epoch));
  if (seconds < 90) return "just now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return minutes + " min ago";
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return hours + (hours === 1 ? " hour ago" : " hours ago");
  const days = Math.floor(hours / 24);
  return days + (days === 1 ? " day ago" : " days ago");
}

function duration(seconds) {
  const secs = Math.max(0, Number(seconds) || 0);
  if (secs >= 3600) return Math.floor(secs / 3600) + " h " + String(Math.floor(secs % 3600 / 60)).padStart(2, "0") + " min";
  if (secs >= 60) return Math.floor(secs / 60) + " min " + String(Math.floor(secs % 60)).padStart(2, "0") + " s";
  return Math.round(secs) + " s";
}

function sessionRow(session) {
  const row = el("a", "session-row");
  row.href = "sessions.html?port=" + encodeURIComponent(session.port);
  const top = el("div", "session-row-top");
  top.append(el("b", "", session.name || session.port), el("span", "note", when(session.started)));
  row.append(top);
  row.append(el("div", "note", (session.build || "build unknown") + " \u00b7 played " + duration(session.seconds)));
  const stats = el("div", "session-row-stats");
  stats.append(el("span", "strong", session.avg ? session.avg.toFixed(1) + " fps" : "no frame data"));
  if (session.low1) stats.append(el("span", "note", "1% low " + session.low1.toFixed(1)));
  if (session.shot_count) {
    stats.append(el("span", "note", session.shot_count +
      (session.shot_count === 1 ? " screenshot" : " screenshots")));
  }
  stats.append(el("span", "note", session.os === "linux" ? "Linux" : "Windows"));
  row.append(stats);
  return row;
}

function gpuClass(gpu) {
  const upper = (gpu || "").toUpperCase();
  if (upper.startsWith("NV")) return "nv";
  if (upper.startsWith("AM")) return "amd";
  return "";
}

function gpuTag(gpu) {
  if (!gpu) return null;
  const upper = gpu.toUpperCase();
  const label = upper.startsWith("NVIDIA") ? "NVIDIA" : upper.startsWith("AMD") ? "AMD" : gpu;
  const tag = el("span", "gpu " + gpuClass(gpu));
  tag.textContent = label;
  return tag;
}

function verdictCell(verdict) {
  const wrap = el("div", "verdict");
  const bar = el("div", verdict ? "bar" : "bar none");
  if (verdict) {
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((verdict / 5) * 100) + "%"; });
    bar.append(fill);
  }
  wrap.append(bar, el("span", "num" + (verdict ? "" : " zero"), verdict ? verdict.toFixed(1) : "—"));
  return wrap;
}

function progressCell(score) {
  if (!score) return el("span", "num zero", "—");
  const wrap = el("div", "verdict");
  const bar = el("div", "bar");
  const fill = el("i");
  soon(() => { fill.style.width = Math.round(score) + "%"; });
  bar.append(fill);
  wrap.append(bar, el("span", "num", Math.round(score) + "%"));
  return wrap;
}

function say(host, text) {
  host.replaceChildren(el("p", "note", text));
}

/* ---------------------------------------------------------------- state in the address bar */

function readState() {
  const params = new URLSearchParams(location.search);
  const sort = params.get("sort");
  const gpu = params.get("gpu");
  STATE.sort = SORTS[sort] ? sort : STATE.sort;
  STATE.gpu = ["NVIDIA", "AMD"].includes(gpu) ? gpu : "all";
  STATE.q = params.get("q") || "";
}

function writeState() {
  const params = new URLSearchParams();
  if (STATE.sort !== "playing") params.set("sort", STATE.sort);
  if (STATE.gpu !== "all") params.set("gpu", STATE.gpu);
  if (STATE.q.trim()) params.set("q", STATE.q.trim());
  const query = params.toString();
  history.replaceState(null, "", query ? "?" + query : location.pathname);
}

function markPressed(selector, attribute, value) {
  for (const button of document.querySelectorAll(selector)) {
    button.setAttribute("aria-pressed", String(button.dataset[attribute] === value));
  }
}

/* ---------------------------------------------------------------- board page */

function drawStatus(data) {
  document.getElementById("st-online").textContent = String(data.online ?? 0);
  document.getElementById("st-playing").textContent = String(data.playing ?? 0);

  // The three totals on the front: inside a port right now, years everyone has played, and every
  // launcher that has ever pinged the board.
  const HOURS_PER_YEAR = 8760;
  const playingNow = Number(data.playing ?? 0);
  const onlineNow = Number(data.online ?? 0);
  const hours = (data.ports || []).reduce((sum, port) => sum + (Number(port.hours) || 0), 0);
  const playedHours = Number(data.played ?? 0) / 3600 || hours;
  const playedYears = playedHours / HOURS_PER_YEAR;
  const setStat = (id, value) => {
    const host = document.getElementById(id);
    if (host) host.textContent = value;
  };
  setStat("stat-playing", playingNow.toLocaleString());
  setStat("stat-playing-sub", onlineNow
    ? `players inside a port right now · ${onlineNow.toLocaleString()} launchers open`
    : "players inside a port right now");
  setStat("stat-hours", playedHours >= 100 ? Math.round(playedHours).toLocaleString() : playedHours.toFixed(1));
  setStat("stat-hours-years", `That's over ${playedYears.toFixed(2)} years`);
  const rate = document.getElementById("stat-hours-rate");
  if (rate) {
    if (playingNow > 0) {
      rate.textContent = "+" + (playingNow >= 60
        ? (playingNow / 60).toFixed(1) + " h per minute"
        : playingNow + " min per minute");
      rate.title = "Each person inside a port adds one minute of playtime every minute.";
      rate.hidden = false;
    } else {
      rate.textContent = "";
      rate.hidden = true;
    }
  }
  setStat("stat-installs", Number(data.installs ?? 0).toLocaleString());
  const retention = data.retention ?? {};
  const activeToday = Number(retention.active_today ?? data.today ?? 0);
  const newToday = Number(retention.new_today ?? data.new_today ?? 0);
  const backAgain = Number(retention.returning ?? 0);
  setStat("today-active", activeToday.toLocaleString());
  setStat("today-new", newToday.toLocaleString());
  setStat("today-returning", backAgain.toLocaleString());
  const todayDate = document.getElementById("today-date");
  if (todayDate && data.generated_at) {
    const stamp = new Date(Number(data.generated_at) * 1000);
    todayDate.textContent = stamp.toLocaleDateString(undefined, {
      weekday: "short", day: "numeric", month: "short", year: "numeric", timeZone: "UTC"
    }) + " · UTC";
    todayDate.title = "The board counts a day in UTC, from 00:00 to 23:59.";
  }
  const barNew = document.getElementById("today-bar-new");
  const barBack = document.getElementById("today-bar-back");
  if (barNew && barBack) {
    const denominator = activeToday || 1;
    barNew.style.width = (newToday / denominator * 100) + "%";
    barBack.style.width = (backAgain / denominator * 100) + "%";
  }
  const deck = data.deck ?? {};
  const deckOnline = Number(deck.online ?? 0);
  const deckTotal = Number(deck.total ?? 0);
  setStat("stat-deck", deckTotal.toLocaleString());
  setStat("stat-deck-sub", deckTotal
    ? `${deckOnline.toLocaleString()} open right now — Steam Decks seen in total`
    : "Steam Decks seen so far");
  const runs = data.runs ?? {};
  const minutes = Number(runs.avg_minutes ?? 0);
  setStat("stat-session", minutes >= 60
    ? (minutes / 60).toFixed(1) + " h"
    : minutes >= 1 ? minutes.toFixed(1) + " min"
    : runs.avg_seconds ? Math.round(runs.avg_seconds) + " s" : "—");
  document.getElementById("st-updated").textContent = "updated " + when(data.generated_at);
  const custom = data.custom?.players ?? 0;
  const wrap = document.getElementById("st-custom-wrap");
  if (wrap) {
    wrap.hidden = custom === 0;
    document.getElementById("st-custom").textContent = String(custom);
  }
}

function drawSide(data) {
  const online = data.online ?? 0;
  const playing = data.playing ?? 0;

  document.getElementById("online").textContent = String(online);

  const systems = data.systems || {};
  const win = systems.windows?.online ?? 0;
  const lin = systems.linux?.online ?? 0;
  const total = win + lin;
  document.getElementById("sys-win").textContent = String(win);
  document.getElementById("sys-lin").textContent = String(lin);
  document.getElementById("split-win").style.width = (total ? (win / total) * 100 : 0) + "%";
  document.getElementById("split-lin").style.width = (total ? (lin / total) * 100 : 0) + "%";

  const installs = data.installs ?? 0;
  document.getElementById("online-note").textContent = total
    ? `${Math.round((win / total) * 100)}% Windows · ${Math.round((lin / total) * 100)}% Linux · ${installs} launcher${installs === 1 ? "" : "s"} seen in all`
    : "nobody has reported in ten minutes";

  document.getElementById("playing").firstChild.textContent = String(playing);
  document.getElementById("playing-sub").textContent = online ? ` of ${online}` : "";
  document.getElementById("playing-note").textContent = playing === 0
    ? "nobody is in a port right now"
    : `${Math.round((playing / Math.max(1, online)) * 100)}% of the people online`;

  const reviews = data.reviews || {};
  const verdicts = reviews.verdict || {};
  const totalReviews = reviews.total ?? 0;
  const scored = Object.entries(verdicts).reduce((sum, [score, n]) => sum + Number(score) * n, 0);
  document.getElementById("reviews").firstChild.textContent = String(totalReviews);
  document.getElementById("reviews-sub").textContent = totalReviews
    ? ` mean ${(scored / totalReviews).toFixed(1)} of 5`
    : "";

  renderDays("chart", "chart-caption", reviews.days || []);
}

function renderDays(hostId, captionId, days) {
  const host = document.getElementById(hostId);
  if (!host) return;
  host.replaceChildren();
  const caption = document.getElementById(captionId);
  if (!days.length || days.every((day) => !day.count)) {
    host.append(el("p", "note", "No reviews in the last two weeks."));
    if (caption) caption.textContent = "";
    return;
  }
  const most = Math.max(1, ...days.map((d) => d.count));
  days.forEach((day, index) => {
    const col = el("div", "col");
    const bar = el("div", "bar" + (day.count ? "" : " empty"));
    bar.title = `${day.day}: ${day.count} review${day.count === 1 ? "" : "s"}`;
    const height = day.count ? Math.max(0.06, day.count / most) : 0.03;
    soon(() => { bar.style.transform = `scaleY(${height})`; });
    const everyOther = (days.length - 1 - index) % 2 === 0;
    col.append(bar, el("div", "day", everyOther ? day.day.slice(8) : ""));
    host.append(col);
  });

  if (caption) {
    caption.textContent = most > 1
      ? `last two weeks, ${most} in the busiest day`
      : "last two weeks, reviews per day";
  }
}

function drawVerdictSpread(reviews) {
  const host = document.getElementById("verdict-spread");
  if (!host) return;
  const words = ["Broken", "Poor", "Playable", "Good", "Great"];
  const spread = reviews?.verdict || {};
  const counts = [1, 2, 3, 4, 5].map((score) => Number(spread[String(score)] || 0));
  const total = counts.reduce((sum, n) => sum + n, 0);
  host.replaceChildren();
  if (!total) {
    host.append(el("span", "note", "No reviews yet."));
    return;
  }
  const most = Math.max(1, ...counts);
  for (let score = 5; score >= 1; score--) {
    const count = counts[score - 1];
    const line = el("div", "line");
    const bar = el("div", "bar");
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((count / most) * 100) + "%"; });
    bar.append(fill);
    line.append(el("span", "label", words[score - 1]), bar, el("span", "num", String(count)));
    host.append(line);
  }
}

function drawRanks(reviews) {
  const fill = (hostId, rows, suffix = "") => {
    const host = document.getElementById(hostId);
    host.replaceChildren();
    if (!rows || !rows.length) {
      host.append(el("span", "note", "No reviews yet."));
      return;
    }
    const most = Math.max(...rows.map((r) => r.count));
    for (const row of rows.slice(0, 3)) {
      const line = el("div", "line");
      const bar = el("div", "bar");
      const inner = el("i");
      soon(() => { inner.style.width = Math.round((row.count / most) * 100) + "%"; });
      bar.append(inner);
      line.append(el("span", "label", row.name + suffix), bar, el("span", "num", String(row.count)));
      host.append(line);
    }
  };
  fill("rank-gpu", reviews?.gpu, "");
  fill("rank-cpu", reviews?.cpu, "");
  fill("rank-ram", reviews?.ram, " GB");
}

function drawPorts(data) {
  const host = document.getElementById("ports");
  const query = STATE.q.trim().toLowerCase();

  const ports = (data.ports || []).filter((port) => {
    if (STATE.gpu !== "all" && (port.gpu || "") !== STATE.gpu) return false;
    if (!query) return true;
    return (port.name || "").toLowerCase().includes(query) || port.id.toLowerCase().includes(query);
  });

  ports.sort((a, b) => {
    if (STATE.sort === "name") return a.name.localeCompare(b.name);
    if (STATE.sort === "progress") return (b.score || 0) - (a.score || 0) || b.reviews - a.reviews;
    if (STATE.sort === "verdict") return (b.verdict || 0) - (a.verdict || 0) || b.reviews - a.reviews;
    if (STATE.sort === "reviews") return (b.verdict || 0) - (a.verdict || 0) || b.reviews - a.reviews;
    return b.playing - a.playing || b.online - a.online || b.reviews - a.reviews;
  });

  host.replaceChildren();
  const total = (data.ports || []).length;
  document.getElementById("count").textContent = ports.length === total
    ? `${total} ports, ${SORTS[STATE.sort] || SORTS.playing}`
    : `${ports.length} of ${total} ports, ${SORTS[STATE.sort] || SORTS.playing}`;

  const head = el("div", "row head");
  head.append(el("span", "", "Port"), el("span", "col-num h-playing", "Playing"),
    el("span", "h-progress", "Progress"), el("span", "h-verdict", "Verdict"),
    el("span", "col-num h-reviews", "Reviews"));
  host.append(head);

  if (!ports.length) {
    host.append(el("div", "empty", query
      ? `No port matches “${STATE.q}”.`
      : "No port matches these filters."));
    return;
  }

  for (const port of ports) {
    const row = el("a", "row link");
    row.href = "port.html?id=" + encodeURIComponent(port.id);
    if (port.last_review) row.title = "last review " + when(port.last_review);

    const name = el("div", "port-name");
    if (port.playing > 0) name.append(el("span", "dot"));
    name.append(el("span", "n", port.name || port.id));
    const tag = gpuTag(port.gpu);
    if (tag) name.append(tag);
    if (port.custom) {
      const custom = el("span", "badge soon", "custom");
      custom.title = "A runner somebody made up: not checked by the board";
      name.append(custom);
    }
    if (port.gone) {
      const gone = el("span", "badge soon", "NUKED");
      gone.title = "The repository has been taken down; this port cannot be installed.";
      name.append(gone);
    }
    if (port.verified) {
      const measured = port.source === "buildwatch";
      const tick = el("span", "tick" + (measured ? " bw" : ""), "\u2713");
      tick.title = measured
        ? "measured by Build Watch, not estimated"
        : "verified, but not by Build Watch";
      name.append(tick);
    }

    const playing = el("span", "num col-num h-playing" + (port.playing ? "" : " zero"), String(port.playing));
    const progress = progressCell(port.score);
    progress.classList.add("h-progress");
    const verdict = verdictCell(port.verdict);
    verdict.classList.add("h-verdict");
    const reviews = el("span", "col-num h-reviews num" + (port.reviews ? "" : " zero"), String(port.reviews));

    row.append(name, playing, progress, verdict, reviews);
    host.append(row);
  }
}

function drawRecent(reviews) {
  const host = document.getElementById("recent");
  host.replaceChildren();
  if (!reviews || !reviews.length) {
    say(host, "No reviews yet.");
    return;
  }
  for (const review of reviews) {
    const row = el("div", "review");
    const top = el("div", "top");
    const link = el("a", "", review.name);
    link.href = "port.html?id=" + encodeURIComponent(review.port);
    link.style.color = "#A78BFF";
    top.append(link, el("span", "v", review.verdict + "/5"),
      el("span", "", VERDICT_WORDS[review.verdict - 1] || ""),
      el("span", "when", when(review.at)));
    const rig = el("div", "rig");
    const system = review.os === "linux" ? "Linux" : review.os === "windows" ? "Windows" : "";
    rig.textContent = [system, review.cpu, review.ram_gb ? review.ram_gb + " GB" : "", review.gpu].filter(Boolean).join(" · ");
    row.append(top, rig);

    const facts = el("div", "facts");
    if (review.reached) facts.append(el("span", "chip", REACHED_WORDS[review.reached] || review.reached));
    if (review.fps) {
      const fps = el("span");
      fps.append(document.createTextNode("fps "), el("b", "", String(review.fps)));
      facts.append(fps);
    }
    for (const issue of review.issues || []) facts.append(el("span", "chip", ISSUE_WORDS[issue] || issue));
    if (facts.childNodes.length) row.append(facts);
    host.append(row);
  }
}

function offline() {
  document.getElementById("offline").hidden = false;
  document.getElementById("count").textContent = "counts unavailable";
  document.getElementById("st-updated").textContent = "the board cannot be reached";
  document.getElementById("playing").firstChild.textContent = "\u2014";
  document.getElementById("playing-sub").textContent = "";
  document.getElementById("reviews").firstChild.textContent = "\u2014";
  document.getElementById("reviews-sub").textContent = "";
  document.getElementById("split-win").style.width = "0%";
  document.getElementById("split-lin").style.width = "0%";
  ["sys-win", "sys-lin", "online"].forEach((id) => { document.getElementById(id).textContent = "\u2014"; });
  ["stat-playing", "stat-hours", "stat-installs"].forEach((id) => {
    const host = document.getElementById(id);
    if (host) host.textContent = "\u2014";
  });
  say(document.getElementById("ports"), "The board cannot be reached right now.");
  say(document.getElementById("recent"), "The board cannot be reached right now.");
  drawRanks(null);
  document.getElementById("chart").replaceChildren();
}

/* The site's own daily views, a count of pages opened — not people, not launchers. */
async function drawViews() {
  const host = document.getElementById("stat-views");
  if (!host) return;
  try {
    const data = await get("/api/views?days=14");
    const days = data.days || [];
    const today = Number(data.today ?? (days.length ? days[days.length - 1].views : 0));
    const yesterday = days.length > 1 ? Number(days[days.length - 2].views) : 0;
    host.textContent = today.toLocaleString();
    const sub = document.getElementById("stat-views-sub");
    if (sub) {
      sub.textContent = "pages opened on this site today"
        + (yesterday ? ` · ${yesterday.toLocaleString()} yesterday` : "");
    }
  } catch {
    host.textContent = "–";
  }
}

async function boardPage() {
  readState();

  const search = document.getElementById("search");
  if (search) search.value = STATE.q;
  markPressed("[data-sort]", "sort", STATE.sort);
  markPressed("[data-gpu]", "gpu", STATE.gpu);

  const load = async () => {
    try {
      lastBoard = await get("/api/board");
      drawStatus(lastBoard);
      drawSide(lastBoard);
      drawRanks(lastBoard.reviews);
  drawVerdictSpread(lastBoard.reviews);
      drawPorts(lastBoard);
      drawRecent(lastBoard.recent);
      document.getElementById("offline").hidden = true;
    } catch {
      offline();
    }
  };

  for (const button of document.querySelectorAll("[data-sort]")) {
    button.addEventListener("click", () => {
      STATE.sort = button.dataset.sort;
      markPressed("[data-sort]", "sort", STATE.sort);
      writeState();
      if (lastBoard) drawPorts(lastBoard);
    });
  }

  for (const button of document.querySelectorAll("[data-gpu]")) {
    button.addEventListener("click", () => {
      STATE.gpu = button.dataset.gpu;
      markPressed("[data-gpu]", "gpu", STATE.gpu);
      writeState();
      if (lastBoard) drawPorts(lastBoard);
    });
  }

  if (search) {
    search.addEventListener("input", () => {
      STATE.q = search.value;
      writeState();
      if (lastBoard) drawPorts(lastBoard);
    });
  }

  // "/" jumps to the search box, Escape clears it, the way a list like this should behave.
  document.addEventListener("keydown", (event) => {
    if (event.key === "/" && document.activeElement !== search && search) {
      event.preventDefault();
      search.focus();
    } else if (event.key === "Escape" && document.activeElement === search) {
      search.value = "";
      STATE.q = "";
      writeState();
      if (lastBoard) drawPorts(lastBoard);
      search.blur();
    }
  });

  await load();
  drawViews();
  setInterval(load, 30000);
  setInterval(drawViews, 60000);
}

/* ---------------------------------------------------------------- port page */

function drawDistribution(reviews) {
  const host = document.getElementById("dist");
  host.replaceChildren();
  const counts = [0, 0, 0, 0, 0];
  for (const review of reviews) counts[review.verdict - 1]++;
  const most = Math.max(1, ...counts);
  for (let score = 5; score >= 1; score--) {
    const line = el("div", "line");
    const bar = el("div", "bar");
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((counts[score - 1] / most) * 100) + "%"; });
    bar.append(fill);
    line.append(el("span", "label", VERDICT_WORDS[score - 1]), bar, el("span", "num", String(counts[score - 1])));
    host.append(line);
  }
}

function drawDownloads(downloads) {
  const panel = document.getElementById("downloads-panel");
  const host = document.getElementById("downloads");
  if (!panel || !host) return;
  if (!downloads || !downloads.length) {
    panel.hidden = true;
    return;
  }
  panel.hidden = false;
  host.replaceChildren();
  for (const item of downloads) {
    const line = el("a", "download");
    line.href = item.url;
    line.setAttribute("download", "");
    if (item.sha256) line.title = "SHA-256 " + item.sha256;
    line.append(el("span", "label", item.label),
      el("span", "num", item.bytes ? (item.bytes / 1024 / 1024).toFixed(1) + " MB" : ""));
    host.append(line);
  }
}

function drawStages(stages) {
  const host = document.getElementById("stages");
  if (!host) return;
  host.replaceChildren();
  const order = ["menu", "prologue", "ingame", "mission"];
  const total = order.reduce((sum, key) => sum + (stages?.[key] || 0), 0);
  if (!total) {
    host.append(el("span", "note", "no reviews yet"));
    return;
  }
  const most = Math.max(...order.map((key) => stages?.[key] || 0), 1);
  for (const key of order) {
    const count = stages?.[key] || 0;
    const line = el("div", "line");
    const bar = el("div", "bar");
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((count / most) * 100) + "%"; });
    bar.append(fill);
    line.append(el("span", "label", REACHED_WORDS[key]), bar, el("span", "num", String(count)));
    host.append(line);
  }
}

function drawDistros(distros) {
  const host = document.getElementById("distros");
  const panel = document.getElementById("distros-panel");
  if (!host || !panel) return;
  host.replaceChildren();
  if (!distros || !distros.length) {
    panel.hidden = true;
    return;
  }
  panel.hidden = false;
  const most = Math.max(...distros.map((item) => item.count), 1);
  for (const item of distros) {
    const line = el("div", "line");
    const bar = el("div", "bar");
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((item.count / most) * 100) + "%"; });
    bar.append(fill);
    const name = el("span", "label", item.name);
    name.title = item.name;
    line.append(name, bar, el("span", "num", String(item.count)));
    host.append(line);
  }
}

function drawHardware(hostId, rows, suffix) {
  const host = document.getElementById(hostId);
  if (!host) return;
  host.replaceChildren();
  if (!rows || !rows.length) {
    host.append(el("span", "note", "no machines yet"));
    return;
  }
  const most = Math.max(...rows.map((row) => row.count), 1);
  for (const row of rows.slice(0, 3)) {
    const line = el("div", "line");
    const bar = el("div", "bar");
    const fill = el("i");
    soon(() => { fill.style.width = Math.round((row.count / most) * 100) + "%"; });
    bar.append(fill);
    line.append(el("span", "label", String(row.name) + suffix), bar,
                el("span", "num", String(row.count)));
    host.append(line);
  }
}

function drawPortExtras(port) {
  const playing = port.playing ?? 0;
  const host = document.getElementById("port-playing");
  if (host) host.textContent = String(playing);

  const hours = Number(port.hours ?? 0);
  const hoursHost = document.getElementById("port-hours");
  if (hoursHost) hoursHost.textContent = hours > 0 ? hours.toFixed(1) : "0";
  const hoursNote = document.getElementById("port-hours-note");
  if (hoursNote) {
    const average = Number(port.avg_session ?? 0);
    hoursNote.textContent = average > 0
      ? `hours across every sharing launcher · ${average < 1 ? "<1" : Math.round(average)} min average run`
      : "hours across every sharing launcher";
  }
  const note = document.getElementById("port-playing-note");
  if (note) {
    note.textContent = playing
      ? `playing this moment of ${port.online ?? 0} launcher${(port.online ?? 0) === 1 ? "" : "s"} seen here`
      : "nobody is in this port right now";
  }

  const players = port.players || {};
  const win = players.windows ?? 0;
  const lin = players.linux ?? 0;
  const total = win + lin;
  const winHost = document.getElementById("port-win");
  const linHost = document.getElementById("port-lin");
  if (winHost) winHost.textContent = String(win);
  if (linHost) linHost.textContent = String(lin);

  const hardware = port.hardware || {};
  drawHardware("hw-gpu", hardware.gpu, "");
  drawHardware("hw-cpu", hardware.cpu, "");
  drawHardware("hw-ram", hardware.ram, " GB");
  renderDays("port-chart", "port-chart-caption", port.days || []);
}

function drawReviewList(reviews) {
  const host = document.getElementById("reviews");
  host.replaceChildren();
  if (!reviews.length) {
    say(host, "No reviews yet for this port.");
    return;
  }
  for (const review of reviews) {
    const card = el("div", "review");
    const top = el("div", "top");
    top.append(el("span", "v", review.verdict + "/5"),
      el("span", "", VERDICT_WORDS[review.verdict - 1] || ""),
      el("span", "when", when(review.at)));
    const rig = el("div", "rig");
    const system = review.os === "linux" ? "Linux" : review.os === "windows" ? "Windows" : "";
    rig.textContent = [system, review.cpu, review.ram_gb ? review.ram_gb + " GB" : "", review.gpu].filter(Boolean).join(" · ");
    card.append(top, rig);

    const facts = el("div", "facts");
    if (review.reached) facts.append(el("span", "chip", REACHED_WORDS[review.reached] || review.reached));
    if (review.fps) {
      const fps = el("span");
      fps.append(document.createTextNode("fps "), el("b", "", String(review.fps)));
      facts.append(fps);
    }
    if (review.resolution) {
      const res = el("span");
      res.append(document.createTextNode("at "), el("b", "", review.resolution));
      facts.append(res);
    }
    if (review.version) {
      const version = el("span");
      version.append(document.createTextNode("launcher "), el("b", "", review.version));
      facts.append(version);
    }
    for (const issue of review.issues || []) facts.append(el("span", "chip", ISSUE_WORDS[issue] || issue));
    if (facts.childNodes.length) card.append(facts);
    host.append(card);
  }
}

async function portPage() {
  const id = new URLSearchParams(location.search).get("id");
  const title = document.getElementById("port-title");
  if (!id) {
    document.title = "No port named \u2014 Vice Board";
    title.textContent = "No port named";
    document.getElementById("port-meta").textContent = "A port page needs a port: open one from the board.";
    say(document.getElementById("reviews"), "Nothing to show.");
    say(document.getElementById("dist"), "Nothing to show.");
    return;
  }
  document.title = id + " \u2014 Vice Board";

  const readBoard = async () => {
    try {
      const data = await get("/api/board");
      const port = (data.ports || []).find((p) => p.id === id);
      if (!port) {
        title.textContent = id;
        document.getElementById("port-meta").textContent =
          "The board has no numbers for this port. It may have been renamed, or nobody has run it yet.";
        say(document.getElementById("dist"), "No reviews yet.");
        document.getElementById("issue-list").replaceChildren(el("span", "note", "nothing reported"));
        document.getElementById("port-ring").textContent = "\u2014";
        return;
      }
      title.textContent = port.name || port.id;
      const tag = gpuTag(port.gpu);
      const gpuHost = document.getElementById("port-gpu");
      gpuHost.replaceChildren();
      if (tag) gpuHost.append(tag);
      if (port.verified) {
        const tick = el("span", "tick", "\u2713 verified");
        tick.title = "measured by Build Watch, not estimated";
        gpuHost.append(tick);
      }
      if (port.gone) {
        const gone = el("span", "badge soon", "NUKED");
        gone.title = "The repository has been taken down; this port cannot be installed.";
        gpuHost.append(gone);
      }
      document.getElementById("port-meta").textContent =
        [port.score ? `${port.score}% built` : "", `${port.playing} playing`, `${port.online} online`,
         `${port.reviews} review${port.reviews === 1 ? "" : "s"}`,
         port.avg_fps ? `${port.avg_fps} fps reported` : ""].filter(Boolean).join(" · ");
      if (port.gone) {
        document.getElementById("port-meta").insertAdjacentElement("afterend",
          el("p", "note", "This port's repository has been taken down, so it cannot be installed. Its history stays here."));
      }

      const ring = document.getElementById("port-ring");
      ring.textContent = port.verdict ? port.verdict.toFixed(1) + " / 5" : "no reviews";
      ring.title = port.verdict ? `${port.verdict.toFixed(1)} of 5 on average` : "no reviews yet";

      drawStages(port.stages);
      drawDistros(port.distros);
      drawDownloads(port.downloads);
      drawPortExtras(port);

      const chips = document.getElementById("issue-list");
      chips.replaceChildren();
      const entries = Object.entries(port.issues || {}).sort((a, b) => b[1] - a[1]);
      if (!entries.length) chips.append(el("span", "note", "none reported"));
      for (const [name, count] of entries) {
        const chip = el("span", "chip");
        chip.append(document.createTextNode((ISSUE_WORDS[name] || name) + " "), el("b", "", String(count)));
        chips.append(chip);
      }
    } catch {
      title.textContent = "Port " + id;
      document.getElementById("port-meta").textContent = "Counts unavailable right now.";
      document.getElementById("issue-list").replaceChildren(el("span", "note", "unavailable right now"));
    }
  };

  const readReviews = async () => {
    try {
      const reviews = await get("/api/reviews?port=" + encodeURIComponent(id));
      // A review older than fifteen days no longer counts or shows: the page tracks how the build
      // is doing now, and a newer, better review should not be outweighed by old ones.
      const cutoff = Math.floor(Date.now() / 1000) - 15 * 86400;
      const fresh = (reviews.reviews || []).filter((review) => review.at >= cutoff);
      drawDistribution(fresh);
      drawReviewList(fresh);
    } catch {
      say(document.getElementById("reviews"), "Reviews unavailable right now.");
      say(document.getElementById("dist"), "Unavailable right now.");
    }
  };

  const readSessions = async () => {
    const host = document.getElementById("port-sessions");
    if (!host) return;
    try {
      const data = await get("/api/sessions?port=" + encodeURIComponent(id) + "&limit=6");
      const rows = data.sessions || [];
      if (!rows.length) {
        host.hidden = true;
        document.getElementById("port-sessions-head").style.display = "none";
        return;
      }
      host.replaceChildren();
      for (const session of rows) host.append(sessionRow(session));
      host.hidden = false;
      document.getElementById("port-sessions-head").style.display = "flex";
      const all = document.getElementById("port-sessions-all");
      all.href = "sessions.html?port=" + encodeURIComponent(id);
    } catch {
      host.hidden = true;
      document.getElementById("port-sessions-head").style.display = "none";
    }
  };

  await Promise.all([readBoard(), readReviews(), readSessions()]);
  setInterval(() => { readBoard(); readReviews(); readSessions(); }, 30000);
}

/* ---------------------------------------------------------------- start */

if (document.getElementById("ports")) boardPage();
if (document.getElementById("port-title")) portPage();
