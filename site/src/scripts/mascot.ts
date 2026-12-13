// Project three strokes onto a sphere, then print their edges on a Bayer screen.
// The static gold shading stays fixed as the face turns toward the pointer.
const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const inks = [
  [64, 27, 18],
  [191, 73, 21],
  [255, 177, 37],
  [250, 218, 94],
  [255, 243, 171],
];
const { sqrt, sin, cos, min, max, floor, round, abs, hypot } = Math;
const threshold = (x: number, y: number) => (bayer[(x & 3) + (y & 3) * 4]! + 0.5) / 16;

function shade(size: number) {
  const image = new ImageData(size, size);
  for (let j = 0; j < size; j++)
    for (let i = 0; i < size; i++) {
      const x = ((i + 0.5) * 2) / size - 1,
        y = ((j + 0.5) * 2) / size - 1;
      const z = sqrt(max(0, 1 - x * x - y * y));
      const light = max(0, -0.43 * x - 0.48 * y + 0.765 * z);
      const rim = max(0, 0.51 * x + 0.76 * y) * (1 - z) ** 2;
      const tone = min(4, 0.34 + light * 3.44 + 0.23 * light ** 12 + 2.25 * rim);
      const lower = floor(tone),
        upper = min(4, lower + 1);
      const mix = tone - lower;
      const coverage = mix * 0.15 + (mix > threshold(i, j) ? 0.85 : 0);
      const p = (j * size + i) * 4;
      for (let k = 0; k < 3; k++) {
        const a = inks[lower]![k]!,
          b = inks[upper]![k]!;
        image.data[p + k] = a + (b - a) * coverage;
      }
      image.data[p + 3] = 255;
    }
  return image;
}

export function mascot(ctx: CanvasRenderingContext2D) {
  const canvas = ctx.canvas;
  const disc = document.createElement("canvas");
  const print = disc.getContext("2d")!;
  let base: ImageData, face: ImageData;
  let yaw = 0,
    tilt = 0,
    goalX = 0,
    goalY = 0,
    frame = 0,
    last = 0,
    enabled = false;

  function render() {
    const size = disc.width;
    const ca = cos(yaw),
      sa = sin(yaw),
      cb = cos(tilt),
      sb = sin(tilt);
    face.data.set(base.data);
    function stroke(x: number, y: number, half: number, color: number[]) {
      // Stamp small, slightly squared pixels along the projected curve.
      const radius = size * 0.019;
      const steps = Math.ceil(half * size * 2);
      for (let i = 0; i <= steps; i++) {
        const u = x + half * ((2 * i) / steps - 1);
        const depth = sqrt(1 - u * u - y * y);
        const cx = ((1 + u * ca + (depth * cb - y * sb) * sa) * size) / 2;
        const cy = ((1 + y * cb + depth * sb) * size) / 2;
        const reach = Math.ceil(radius + 1);
        for (let j = floor(cy) - reach; j <= cy + reach; j++)
          for (let k = floor(cx) - reach; k <= cx + reach; k++) {
            const dx = abs(k + 0.5 - cx),
              dy = abs(j + 0.5 - cy);
            const distance = max(dx, dy) * 0.45 + hypot(dx, dy) * 0.55;
            const edge = radius - distance + (threshold(k, j) - 0.5) * 0.72;
            if (edge < -0.4) continue;
            const offset = (j * size + k) * 4;
            const weight = min(1, (edge + 0.4) * 1.25);
            for (let channel = 0; channel < 3; channel++) {
              const bg = base.data[offset + channel]!;
              const ink = color[channel]!;
              const current = face.data[offset + channel]!;
              const next = bg + (ink - bg) * weight;
              if (abs(ink - next) < abs(ink - current)) face.data[offset + channel] = next;
            }
          }
      }
    }
    stroke(-0.34, -0.257, 0.108, [48, 39, 32]);
    stroke(0.34, -0.257, 0.108, [48, 39, 32]);
    stroke(0.023, 0.26, 0.37, [252, 65, 65]);
    print.putImageData(face, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(disc, 0, 0, canvas.width, canvas.height);
  }
  function step(now: number) {
    frame = 0;
    const k = 1 - Math.exp(-(last ? min(64, now - last) : 16) / 70);
    yaw += (goalX - yaw) * k;
    tilt += (goalY - tilt) * k;
    last = now;
    render();
    if (abs(yaw - goalX) + abs(tilt - goalY) > 0.0005) frame = requestAnimationFrame(step);
    else last = 0;
  }
  function aim(x: number, y: number) {
    if (!enabled) return;
    goalX = x;
    goalY = y;
    frame ||= requestAnimationFrame(step);
  }
  document.addEventListener("pointermove", (event) => {
    if (!enabled || event.pointerType !== "mouse") return;
    const box = canvas.getBoundingClientRect();
    const dx = (event.clientX - box.left) / box.width - 0.5;
    const dy = (event.clientY - box.top) / box.height - 0.5;
    aim(0.46 * Math.tanh(dx * 1.26), 0.29 * Math.tanh(dy * 1.43));
  });
  document.documentElement.addEventListener("pointerleave", () => aim(0, 0));
  window.addEventListener("blur", () => aim(0, 0));
  return (diameter: number, canTurn: boolean) => {
    enabled = canTurn;
    cancelAnimationFrame(frame);
    frame = last = goalX = goalY = yaw = tilt = 0;
    const size = round(min(220, max(96, diameter * 0.46)));
    if (!base || size !== disc.width) {
      disc.width = disc.height = size;
      base = shade(size);
      face = print.createImageData(size, size);
    }
    canvas.width = canvas.height = round(diameter * min(2, devicePixelRatio));
    canvas.style.width = diameter + "px";
    render();
  };
}
