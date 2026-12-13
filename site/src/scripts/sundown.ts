import { mascot } from "./mascot.ts";
import { scenery } from "./scenery.ts";

function mount(land: HTMLElement, weather: CanvasRenderingContext2D, face: CanvasRenderingContext2D) {
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const portrait = matchMedia(
    "(max-aspect-ratio: 1/1), (max-width: 759px) and (min-height: 501px), (max-width: 559px)",
  );
  const place = mascot(face);
  const compact = land.hasAttribute("data-compact");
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
      scene = scenery(weather, narrow);
    }
    const { W, H, X, headY, headR, paint } = scene;
    const ratio = Math.min(devicePixelRatio, 2, 2400 / width);
    weather.canvas.width = Math.round(width * ratio);
    // The portrait sky extends behind the copy. Anchor the trees to the lake.
    weather.canvas.height = Math.round(weather.canvas.clientHeight * ratio);
    const printHeight = Math.round(height * ratio);
    weather.setTransform(
      weather.canvas.width / W,
      0,
      0,
      printHeight / H,
      0,
      weather.canvas.height - printHeight,
    );
    const animate = visible && !motion.matches && !document.hidden;
    face.canvas.style.left = (X / W) * 100 + "%";
    face.canvas.style.top = (headY / H) * 100 + "%";
    place(2 * headR * Math.min(width / W, (height / H) * 1.24), animate);
    paint(0);
    if (!animate) return;
    const start = performance.now();
    const interval = 1000 / (narrow ? 20 : 30);
    let next = start + interval;
    function tick(now: number) {
      if (now >= next) {
        paint((now - start) / 1000);
        next = now + interval - ((now - next) % interval);
      }
      frame = requestAnimationFrame(tick);
    }
    frame = requestAnimationFrame(tick);
  }
  new ResizeObserver(draw).observe(land);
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
