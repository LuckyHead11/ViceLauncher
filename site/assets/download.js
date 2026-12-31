/* Downloads: the right file first, then every file and every version. */
"use strict";
(() => {
  const { $, el, n, get, link, date } = VB;
  function show(stats) {
    const all = stats.releases, latest = all?.latest;
    if (!latest) throw new Error("no release list");
    const when = (at) => date(Date.parse(at) / 1000);
    for (const row of document.querySelectorAll(".file")) {
      const file = latest.files.find((f) => f.kind === row.dataset.kind);
      if (!file) { row.hidden = true; continue; }
      row.querySelector("a").href = file.url;
      row.querySelector("a").setAttribute("aria-label", "Download " + file.name);
      row.querySelector("[data-size]").textContent = VB.size(file.bytes);
      row.querySelector("[data-count]").textContent = n(file.downloads) + " downloads";
    }
    $("files-note").textContent = `Version ${latest.version}, from ${when(latest.at)}.`;
    const pick = VB.pickFile(latest.files);
    if (pick.file) {
      $("offer").href = pick.file.url;
      $("offer").textContent = "Download for " + pick.name;
      $("offer-title").textContent = `ViceLauncher ${latest.version} for ${pick.name}`;
      $("offer-note").textContent = `${{ Windows: "Installer", Mac: "Mac app" }[pick.name] || "AppImage"}, ${VB.size(pick.file.bytes)}, from ${when(latest.at)}.`;
    } else $("offer-note").textContent = `Version ${latest.version}, for Windows, Linux and Mac computers.`;
    const recent = all.list.slice(0, 12).reverse();
    VB.columns($("by-version"), { label: "Downloads by version", first: "Version", height: 240, labels: recent.map((r) => r.version), long: recent.map((r) => r.version + ", " + when(r.at)),
      series: [{ name: "Windows", colour: "#5B8DEF", values: recent.map((r) => r.windows) }, { name: "Linux", colour: "#C08A2E", values: recent.map((r) => r.linux) }, { name: "Mac", colour: "#2FA89A", values: recent.map((r) => r.mac || 0) }] });
    const windows = all.list.reduce((t, r) => t + r.windows, 0), linux = all.list.reduce((t, r) => t + r.linux, 0), mac = all.list.reduce((t, r) => t + (r.mac || 0), 0);
    const facts = [["Downloads", n(all.total)], ["For Windows", n(windows)], ["For Linux", n(linux)], ["For Mac", n(mac)], ["Releases", n(all.list.length)], ["Launchers seen this week", n(stats.versions.reduce((t, v) => t + v.launchers, 0))]];
    $("totals").replaceChildren(...facts.map(([a, b]) => el("div", "", el("dt", "", a), el("dd", "", b))));
    VB.table($("versions"), { rows: all.list, limit: 8, cols: [
      { key: "version", label: "Version", sort: false, cell: (r) => link(r.url, r.version, "strong") },
      { key: "at", label: "Released", sort: false, cell: (r) => when(r.at) },
      { key: "windows", label: "Windows", num: true, sort: false, low: true },
      { key: "linux", label: "Linux", num: true, sort: false, low: true },
      { key: "mac", label: "Mac", num: true, sort: false, low: true, cell: (r) => n(r.mac || 0) },
      { key: "downloads", label: "Downloads", num: true, sort: false },
      { key: "url", label: "", sort: false, cell: (r) => link(r.url, "What changed") },
    ] });
  }
  VB.every(async () => show(await get("/api/stats")));
  get("/api/stats").then(show).catch(() => {
    for (const id of ["by-version", "versions", "totals"]) VB.empty($(id), "The counts cannot be read right now. The buttons above still open the newest release.");
  });
})();
