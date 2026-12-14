const site = document.querySelector("#site");
const canvas = site.querySelector(".scene");
const weather = site.querySelector(".weather");
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const icons = {
  down: "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
  back: "M20 12H4m7-7-7 7 7 7",
  window: "M3 4h18v16H3zM3 9h18M7 6.5h.1m2.9 0h.1",
  external: "M6 18 18 6M7 6h11v11",
};
const packages = [
  {
    name: "macOS",
    icon: "apple",
    format: "DMG",
    needs: "Apple silicon / macOS 13+",
    file: "Bruhs-macOS-arm64.dmg",
  },
  {
    name: "Windows",
    icon: "windows",
    format: "EXE",
    needs: "x64 / WebView2 / Visual C++",
    file: "Bruhs-Windows-x64-Setup.exe",
  },
  {
    name: "Linux",
    icon: "linux",
    format: "DEB",
    needs: "x86_64 / Ubuntu 24.04",
    file: "Bruhs-Linux-x64.deb",
  },
];
function icon(name) {
  if (icons[name])
    return (
      '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="' +
      icons[name] +
      '"/></svg>'
    );
  return (
    '<svg aria-hidden="true" viewBox="0 0 24 24" fill="currentColor"><use href="#' + name + '"/></svg>'
  );
}
for (const item of document.querySelectorAll("[data-icon]")) item.innerHTML = icon(item.dataset.icon);
for (const a of site.querySelectorAll("a")) {
  a.target = "_blank";
  a.rel = "noopener";
}
let concept = "sundown",
  page = "home",
  platform = packages[0];
const platforms = site.querySelector(".platforms");
const selected = site.querySelector(".selected");
const installer = site.querySelector("#install");
function preview(pkg) {
  installer.querySelector("strong").textContent = pkg.file;
  installer.querySelector("p").textContent = pkg.needs + ". This mockup doesn’t start a download.";
  installer.showModal();
}
function choose(pkg) {
  platform = pkg;
  selected.querySelector("span").textContent = "Download for " + pkg.name;
  selected.setAttribute("aria-label", "Download for " + pkg.name);
  site.querySelector(".requirements").textContent = pkg.needs + " / " + pkg.format;
  for (const [index, button] of [...platforms.children].entries()) {
    if (concept === "signal") button.setAttribute("aria-pressed", packages[index] === pkg);
    else button.removeAttribute("aria-pressed");
  }
}
for (const pkg of packages) {
  const button = document.createElement("button");
  button.innerHTML =
    icon(pkg.icon) +
    "<span>" +
    pkg.name +
    "<small>" +
    pkg.needs +
    "</small></span><i>" +
    pkg.format +
    icon("down") +
    "</i>";
  button.onclick = () => (concept === "signal" ? choose(pkg) : preview(pkg));
  platforms.append(button);
}
selected.onclick = () => preview(platform);
const dither = document.querySelector(".dither input");
const mascot = makeMascot(site.querySelector(".mascot"), dither.valueAsNumber / 100);
dither.oninput = () => mascot.setDither(dither.valueAsNumber / 100);
const caption = document.querySelector(".caption input");
caption.onchange = () => site.toggleAttribute("data-minimal", !caption.checked);
let sceneFrame;
let visible = true;
let lastLayout;
// Only the page and breakpoint change the print. A resize within one
// layout just scales the landscape and refits the mascot.
let backdrop;

function draw() {
  const narrow = site.clientWidth <= 660;
  const layout = [
    narrow,
    concept,
    page,
    motion.matches,
    document.hidden,
    visible,
    canvas.clientWidth,
    canvas.clientHeight,
    devicePixelRatio,
  ].join();
  if (layout === lastLayout) return;
  lastLayout = layout;
  cancelAnimationFrame(sceneFrame);
  mascot.stop();
  const download = page === "download";
  if (concept === "signal") {
    backdrop = undefined;
    return signal(canvas, download);
  }
  if (!backdrop || backdrop.narrow !== narrow || backdrop.download !== download) {
    backdrop = { narrow, download, ...sundown(canvas, weather, download, narrow) };
  } else {
    backdrop.restore();
  }
  const { paint, x, y, r } = backdrop;
  const animate = !motion.matches && !document.hidden && visible;
  mascot.place(x, y, r, canvas.clientWidth, animate);
  paint(0);
  if (!animate) return;
  const start = performance.now();
  let next = start;
  function tick(now) {
    if (now >= next) {
      paint((now - start) / 1000);
      const interval = 1000 / 30;
      next = now + interval - ((now - next) % interval);
    }
    sceneFrame = requestAnimationFrame(tick);
  }
  sceneFrame = requestAnimationFrame(tick);
}
function display() {
  resetMotion();
  site.dataset.style = concept;
  site.dataset.page = page;
  for (const b of document.querySelectorAll("[data-view]"))
    b.setAttribute("aria-pressed", page === b.dataset.view);
  for (const b of document.querySelectorAll("[data-concept]"))
    b.setAttribute("aria-pressed", concept === b.dataset.concept);
  choose(platform);
  draw();
}
for (const b of document.querySelectorAll("[data-view],[data-concept],[data-go]")) {
  b.onclick = () => {
    concept = b.dataset.concept || concept;
    page = b.dataset.view || b.dataset.go || page;
    display();
    if (b.dataset.go) {
      const heading = site.querySelector(page === "home" ? ".intro h1" : ".downloads h1");
      heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
      site.scrollIntoView({ block: "start" });
    }
  };
}
for (const b of site.querySelectorAll("[data-show]")) {
  b.onclick = () => document.getElementById(b.dataset.show).showModal();
}
for (const d of site.querySelectorAll("dialog"))
  d.addEventListener("click", (e) => {
    if (e.target === d) d.close();
  });
site.addEventListener("pointermove", (e) => {
  if (concept !== "signal" || motion.matches || e.pointerType !== "mouse") return;
  const box = site.getBoundingClientRect();
  canvas.style.transform = "translateY(" + ((e.clientY - box.top) / box.height - 0.5) * 22 + "px)";
});
function resetMotion() {
  canvas.style.transform = "";
}
site.addEventListener("pointerleave", resetMotion);
motion.addEventListener("change", () => {
  resetMotion();
  draw();
});
document.addEventListener("visibilitychange", draw);
display();
new ResizeObserver(draw).observe(canvas.parentElement);

new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  draw();
}).observe(canvas.parentElement);
