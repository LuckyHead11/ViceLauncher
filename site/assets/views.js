/* The site counts its own page views: one anonymous number per page, per tab, per day.
   No cookie, no address, no path is sent — only the count of pages opened. */
(function () {
  const API = new URLSearchParams(location.search).get("api") || "https://vice.kirbybirdies.com";
  const day = new Date().toISOString().slice(0, 10);
  const key = "vb-view:" + day + ":" + location.pathname;
  try {
    if (sessionStorage.getItem(key)) return;
    sessionStorage.setItem(key, "1");
  } catch (_) {}
  fetch(API + "/api/view", {
    method: "POST", mode: "cors", keepalive: true,
    headers: { "Content-Type": "application/json" }, body: "{}"
  }).catch(function () {});
})();
