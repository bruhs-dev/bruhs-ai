import { hatFor, wear } from "../pixel/festive.ts";
import { edges } from "../pixel/outdoors.ts";
import { choose, day, night, onChange } from "../pixel/when.ts";

const nav = document.querySelector<HTMLElement>(".nav");
if (nav) {
  const update = () => nav.toggleAttribute("data-scrolled", window.scrollY > 24);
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

const button = nav?.querySelector<HTMLButtonElement>("[data-time-button]");
const mark = nav?.querySelector<HTMLCanvasElement>(".mark canvas");
const ctx = mark?.getContext("2d");
function show() {
  edges(day.season, night);
  if (button) button.title = night ? "Make it day" : "Make it night";
  button?.setAttribute("aria-label", night ? "Make it day" : "Make it night");
  if (!mark || !ctx) return;
  [mark.width, mark.height] = [34, 38];
  const hat = hatFor(day.holiday);
  // The mark's own 22 by 22 pixels start 6 across and 16 down.
  if (hat) wear(ctx, hat, 17, 17, 0);
}
button?.addEventListener("click", () => choose(!night));
onChange(show);
show();
