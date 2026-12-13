import { mascot } from "./mascot.ts";
import { scenery } from "./scenery.ts";

function mount(land: HTMLElement, weather: CanvasRenderingContext2D, face: CanvasRenderingContext2D) {
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const portrait = matchMedia(
    "(max-aspect-ratio: 1/1), (max-width: 759px) and (min-height: 501px), (max-width: 479px)",
  );
  const place = mascot(face);
  const compact = land.hasAttribute("data-compact");
  const copy = compact ? null : land.previousElementSibling;
  let scene: ReturnType<typeof scenery>;
  let narrow: boolean;
  let visible = true,
    frame = 0;
  function draw() {
    cancelAnimationFrame(frame);
    const width = land.clientWidth,
      height = land.clientHeight;
    if (!width || !height) return;
    const stacked = portrait.matches && !compact;
    if (!scene || stacked !== narrow) {
      narrow = stacked;
      scene = scenery(weather, narrow ? "vertical" : "wide");
    }
    const { W, H, X, headY, headR, paint } = scene;
    const ratio = Math.min(devicePixelRatio, 2, 2400 / width);
    weather.canvas.width = Math.round(width * ratio);
    const printHeight = weather.canvas.clientHeight;
    weather.canvas.height = Math.round(printHeight * ratio);
    weather.setTransform(weather.canvas.width / W, 0, 0, weather.canvas.height / H, 0, 0);
    const animate = visible && !motion.matches && !document.hidden;
    face.canvas.style.left = (X / W) * 100 + "%";
    const center = (headY / H) * printHeight;
    face.canvas.style.top = center + "px";
    let radius = headR * Math.min(width / W, (height / H) * 1.24);
    let titleGap: number | undefined;
    if (narrow && copy) {
      // Reserve room for the longer of the two pages, including on short phones.
      const bounds = copy.getBoundingClientRect();
      const top = land.getBoundingClientRect().top;
      const copyEnd = bounds.bottom - top;
      titleGap = ((bounds.top - top + parseFloat(getComputedStyle(copy).paddingTop) / 2) * H) / printHeight;
      const reserved = parseFloat(getComputedStyle(land).getPropertyValue("--copy-space"));
      radius = Math.min(radius, (height - reserved) / 4.8, center - copyEnd - 8);
    }
    face.canvas.hidden = radius < 16;
    if (!face.canvas.hidden) place(2 * radius, animate);
    paint(0, titleGap);
    if (!animate) return;
    const start = performance.now();
    const interval = 1000 / (narrow ? 20 : 30);
    let next = start + interval;
    function tick(now: number) {
      if (now >= next) {
        paint((now - start) / 1000, titleGap);
        next = now + interval - ((now - next) % interval);
      }
      frame = requestAnimationFrame(tick);
    }
    frame = requestAnimationFrame(tick);
  }
  const resize = new ResizeObserver(draw);
  resize.observe(land);
  if (copy) resize.observe(copy);
  new IntersectionObserver(([entry]) => {
    if (entry && visible !== entry.isIntersecting) {
      visible = entry.isIntersecting;
      draw();
    }
  }).observe(land);
  document.addEventListener("visibilitychange", draw);
  motion.addEventListener("change", draw);
  portrait.addEventListener("change", draw);
}

const land = document.querySelector<HTMLElement>(".landscape");
const weather = land?.querySelector<HTMLCanvasElement>("canvas.weather");
const face = land?.querySelector<HTMLCanvasElement>("canvas.mascot");
const sky = weather?.getContext("2d"),
  sphere = face?.getContext("2d");
if (land && sky && sphere) mount(land, sky, sphere);
