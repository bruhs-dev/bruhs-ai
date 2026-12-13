import { mascot } from "./mascot.ts";

const nav = document.querySelector(".nav");
if (nav instanceof HTMLElement) {
  const update = () => nav.toggleAttribute("data-scrolled", window.scrollY > 0);
  update();
  window.addEventListener("scroll", update, { passive: true });
  new ResizeObserver(() => {
    document.documentElement.style.setProperty("--nav-height", `${nav.getBoundingClientRect().height}px`);
    const id = location.hash.slice(1);
    const target = id ? document.getElementById(id) : null;
    if (!target) return;
    const top = target.getBoundingClientRect().top;
    if (top >= 0 && top < nav.getBoundingClientRect().bottom) target.scrollIntoView({ block: "start", behavior: "instant" });
  }).observe(nav);
}

const mark = nav?.querySelector(".mark");
const canvas = mark?.querySelector("canvas");
// Phones and tablets keep the vector mark, including when zooming in.
const context = document.documentElement.dataset.os === "phone" ? null : canvas?.getContext("2d");
if (mark instanceof HTMLElement && context) {
  const place = mascot(context);
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const draw = () => {
    place(mark.clientWidth, !motion.matches && !document.hidden);
    mark.toggleAttribute("data-ready", true);
  };
  new ResizeObserver(draw).observe(mark);
  motion.addEventListener("change", draw);
  document.addEventListener("visibilitychange", draw);
}
