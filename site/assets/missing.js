"use strict";
VB.get("/api/board").then((board) => VB.bars(VB.$("busy"), board.ports.filter((p) => p.playing).sort((a, b) => b.playing - a.playing).slice(0, 8)
  .map((p) => ({ label: p.name, value: p.playing, href: "port.html?id=" + encodeURIComponent(p.id) })), { empty: "Nobody is in a port this minute." })).catch(() => {});
