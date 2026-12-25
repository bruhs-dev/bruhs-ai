// Day or night, before the first paint. A choice made with the button lasts until the tab closes.
// `?time=night` and `?date=2026-10-31` (src/pixel/when.ts) show the page at another time.
(function () {
  var root = document.documentElement;
  var time = new URLSearchParams(location.search).get("time");
  if (time !== "day" && time !== "night") {
    try { time = sessionStorage.getItem("time"); } catch (error) { time = null; }
  }
  var hour = new Date().getHours();
  if (time !== "day" && time !== "night") time = hour >= 18 || hour < 7 ? "night" : "day";
  root.setAttribute("data-time", time);
  var tint = document.querySelector('meta[name="theme-color"]');
  if (tint) tint.setAttribute("content", time === "night" ? "#191722" : "#7db0ff");
})();
