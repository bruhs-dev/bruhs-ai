// Draw the static half of Sundown at export time. Match scenery.ts coordinates
// so that the moving trees, sun and glints land on the same shore.
function panorama() {
  const W = 1280,
    H = 756,
    X = 938,
    horizon = 543;
  const { sin, PI, abs, floor, sqrt, max, min, exp, hypot } = Math;
  const light = new Float32Array(W * H);
  const inks = [
    "151310",
    "25191a",
    "412026",
    "6a2724",
    "a63620",
    "dc4d1c",
    "fa7623",
    "ff9e35",
    "ffc05c",
    "ffda81",
    "fff0ae",
    "fff9d9",
  ];
  let seed = 1325;
  function random() {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  }
  const field = Float32Array.from({ length: 65536 }, random);
  const clamp = (t) => min(1, max(0, t));
  const mix = (a, b, f) => a + (b - a) * f;
  function noise(x, y = 0) {
    const i = floor(x),
      j = floor(y),
      k = i + j * 257;
    const u = x - i,
      v = y - j;
    return mix(
      mix(field[k & 65535], field[(k + 1) & 65535], u),
      mix(field[(k + 257) & 65535], field[(k + 258) & 65535], u),
      v,
    );
  }
  function rough(x, y) {
    return (
      noise(x, y) * 0.55 +
      noise(2.13 * x, 2.17 * y) * 0.26 +
      noise(4.5 * x, 4.2 * y) * 0.13 +
      noise(8.9 * x, 8.7 * y) * 0.06
    );
  }
  function pixel(x, y, value) {
    if (x >= 0 && x < W && y >= 0 && y < H) light[floor(y) * W + floor(x)] = value;
  }
  function line(x, y, u, v, value, width = 1) {
    const count = max(1, Math.ceil(max(abs(u - x), abs(v - y))));
    for (let i = 0; i <= count; i++) {
      const a = mix(x, u, i / count),
        b = mix(y, v, i / count);
      for (let j = 0; j < width; j++) pixel(a + j, b, value);
    }
  }

  // An amber band of haze and a low sweep of clouds.
  for (let y = 0; y < horizon; y++) {
    for (let x = 0; x < W; x++) {
      const d = x - X;
      const halo = max(0, 1 - hypot(d * 0.81, y - 409) / 354);
      const dusk = clamp((y - 67) / 385);
      const haze = 3.85 + 3.65 * exp(-abs(d) / 485) + 0.85 * exp(-x / 115);
      const bank = rough(d / 193 + 33, (y - 18 * sin(x / 145)) / 36 + 12);
      const vapor = rough(d / 113 + 27, y / 10 + 13);
      const cloud = bank * 0.77 + vapor * 0.23;
      const opacity = clamp((abs(d) - 90) / 100) * clamp((y - 78) / 108);
      const edge = clamp((0.605 - cloud) * 15);
      const shadow = cloud > 0.54 ? edge * 2.25 - 1.6 : 0;
      const value =
        4.9 * halo ** 1.9 +
        haze * dusk ** 1.46 +
        opacity * (shadow + (vapor > 0.68 ? 0.82 : 0) + 0.64 * (bank - 0.48));
      pixel(x, y, max(0, value));
    }
  }
  seed = 411;
  // Plan the silhouette by hand. Sample the snow and the rock strata along
  // the downhill direction so that each peak has its own eroded faces.
  function ridge(points, layer, base, snow) {
    let segment = 1;
    const shape = [];
    for (let x = 0; x < W; x++) {
      const d = x - X;
      while (d > points[segment][0]) segment++;
      const [a, b] = points[segment - 1],
        [u, v] = points[segment];
      const peak = mix(b, v, clamp((d - a) / (u - a)));
      const faults = (rough(x / 29, layer * 73) - 0.5) * 37 + (noise(x / 3, layer * 8) - 0.5) * 6;
      shape[x] = floor(peak + faults);
    }
    for (let x = 0; x < W; x++) {
      const d = x - X,
        dir = d < 0 ? 1 : -1;
      const glow = exp(-abs(d) / 136);
      const top = shape[x];
      for (let y = top; y < horizon; y++) {
        const t = y - top;
        const i = y * W + x;
        const tilt = d < 0 ? 0.47 : -0.55;
        const fault = rough((x + y * tilt * 0.71) / 23 + layer * 19, y / 57);
        const cut = rough((x + y * tilt + fault * 22) / 12, y / 37);
        const ridge = rough((x + y * tilt + fault * 14) / 51 + layer * 7, y / 64);
        const across = min(W - 12, max(12, x + floor(dir * t * 0.25)));
        const angle = (dir * (shape[across + 10] - shape[across - 10])) / 22;
        const faces = angle * 0.22 + 1.1 * ridge + 0.73 * cut - 0.94;
        const highlight = clamp((faces + 0.16) * 2.4) * clamp(1 - t / 114);
        const ice = clamp((faces + 0.08 - t / 135) * 4) * clamp(1 - t / 92);
        light[i] = base + glow * 1.86 + highlight * snow * 0.63 + ice * snow * 0.83 + cut * 0.6 + t * 0.004;
      }
    }
  }

  ridge(
    [
      [-970, 294],
      [-908, 280],
      [-878, 325],
      [-850, 314],
      [-796, 376],
      [-747, 337],
      [-719, 362],
      [-676, 348],
      [-614, 396],
      [-568, 358],
      [-531, 371],
      [-471, 319],
      [-440, 351],
      [-406, 329],
      [-371, 375],
      [-351, 362],
      [-312, 393],
      [-257, 354],
      [-194, 411],
      [-134, 390],
      [-65, 446],
      [-36, 443],
      [5, 467],
      [79, 421],
      [112, 425],
      [203, 341],
      [222, 372],
      [292, 299],
      [400, 384],
    ],
    1,
    2.45,
    3.5,
  );
  ridge(
    [
      [-970, 319],
      [-911, 363],
      [-893, 356],
      [-838, 412],
      [-805, 406],
      [-746, 451],
      [-662, 383],
      [-605, 428],
      [-544, 386],
      [-504, 412],
      [-460, 377],
      [-390, 438],
      [-313, 393],
      [-272, 421],
      [-215, 346],
      [-191, 375],
      [-175, 369],
      [-125, 449],
      [-97, 439],
      [-31, 488],
      [33, 509],
      [131, 447],
      [177, 454],
      [258, 383],
      [302, 398],
      [390, 354],
    ],
    2,
    1.46,
    3.1,
  );
  function pine(x, y, size, tone, lit = 0) {
    const lean = (random() - 0.5) * size * 0.07;
    const trunk = max(1, floor(size * 0.014));
    line(x, y, x + lean, y - size, tone, trunk);
    const count = floor(size * 0.31) + 2;
    for (let j = 1; j < count; j++) {
      const f = j / count;
      const startX = x + lean * (1 - f),
        startY = y - size + size * f * 0.88;
      for (const side of [-1, 1]) {
        const reach = (0.08 + f * 0.92) * (0.37 + random() * 0.7) * size * 0.198;
        const tip = startY + reach * (0.34 + random() * 0.46);
        line(startX, startY, startX + reach * side, tip, tone);
        for (let k = 0; k < reach; k++) {
          const py = mix(startY, tip, k / reach);
          const needle = (0.4 + random()) * (1 + reach * 0.18) * (1 - (k / reach) * 0.5);
          const u = startX + side * k;
          line(u, py - needle * 0.7, u, py + needle, tone);
          if (lit && side * (X - x) > 0 && k > reach * 0.75 && random() > 0.6)
            pixel(u, py - needle * 0.7, lit);
        }
      }
    }
  }

  // Three overlapping spurs end in one waterline.
  function forest(baseline, angle, height, tone, phase) {
    for (let x = 0; x < W; x++) {
      const d = x - X;
      const slope = d < 0 ? -d * 0.53 + sin(x / 83 + phase) * 69 : d;
      const top = floor(baseline - slope * angle + 40 * (rough(x / 118, phase) - 0.5));
      if (top > horizon) continue;
      const value = tone + exp(-abs(d) / 117) * 0.93;
      for (let y = top; y < horizon; y++) pixel(x, y, value + (1.92 * (y - top)) / (horizon - top));
      if (random() > 0.55) pine(x, top + 3, height * (0.33 + random() * 0.85), value);
    }
  }
  forest(541, 0.222, 18, 2.18, 18);
  forest(556, 0.179, 31, 1.06, 45);
  forest(604, 0.26, 58, 0.12, 37);
  // A fine strip of warm light through distant trunks at the edge of the lake.
  for (let x = 0; x < W; x++) {
    const band = rough(x / 97, 51);
    for (let j = 0; j < 5; j++)
      pixel(x, horizon - 1 - j, 1.2 + 4.6 * band + exp(-abs(x - X) / 134) - j * 0.39);
  }
  // Reflect the whole treeline and mountain range in the same lake.
  // Displace the reflection more in the foreground to break up the light.
  for (let y = horizon; y < H; y++) {
    const depth = y - horizon,
      t = depth / (H - horizon);
    const waviness = 1 + t * 3.5;
    for (let x = 0; x < W; x++) {
      const phase = noise(x / (6 * waviness), y * 1.27);
      const offset = (phase - 0.5) * 32 * waviness;
      const dx = x - X + offset * 0.63;
      const reflection = light[floor(horizon - 1 - depth * 0.84) * W + min(W - 1, max(0, floor(x + offset)))];
      const streak = clamp(1 - abs(dx) / (48 + t * 82));
      const glint = noise(x / (11 * waviness) + 9, y * 1.91);
      const specular = clamp((glint + streak * 0.62 - 0.88) * 4);
      const scatter = clamp((glint - 0.51) * 3.4) * (1.65 + 1.55 * clamp(abs(dx) / 320));
      const sheen = 1.47 + exp(-abs(dx) / 368) * 0.47 + noise(x / 122, y / 8) * 0.78;
      const v =
        sheen +
        reflection * 0.52 +
        phase * 0.63 +
        streak * 2.32 +
        specular * 3.61 +
        scatter -
        t * 2.03 -
        0.77;
      pixel(x, y, v);
    }
  }
  // A receding bank of firs on the left. Its reflection is broken by the water.
  function headland(end, base, height, phase) {
    for (let x = 0; x < end; x++) {
      const u = 1 - x / end;
      const edge = floor(base + u * height * 0.27 + (rough(x / 69, phase) - 0.5) * height * 0.097);
      const top = floor(edge - u ** 0.69 * height * (0.67 + 0.56 * rough(x / 103, phase)));
      for (let y = top; y < edge; y++) pixel(x, y, 1.02 + ((edge - y) / height) * 0.96);
      if (random() < 0.23) pine(x, top + 5, 5 + (random() + 0.14) * height * u * 0.67, 0.32, 3.8);
      for (let j = 0; j < height * 0.84 * u; j++) if (random() > 0.15 + j / height) pixel(x, edge + j, 0.24);
    }
  }
  headland(572, 564, 122, 7);
  headland(321, 621, 99, 42);
  for (let x = 0; x < W; x++) {
    const d = x - X;
    const coast = min(666 + x * 0.317, d > 0 ? 771 - (d - 59) * 0.57 : 831 + (d + 304) * 0.076);
    const y = floor(coast + (rough(x / 73, 93) - 0.5) * 54 + (noise(x / 6) - 0.5) * 6);
    if (y >= H) continue;
    for (let j = y; j < H; j++) pixel(x, j, 0);
    if (random() > 0.74) pine(x, y + 9, 29 + random() * 65, 0.12, 2.8);
  }
  // The tips of spindly trees break up the band of light along the far bank.
  for (let x = 0; x < W; x++) {
    const slope = max(0, 1 - abs(x - 530) / 285);
    const base = horizon;
    const rise = slope * (20 + 47 * rough(x / 123, 0) + 8 * sin(x / 34));
    if (rise < 2) continue;
    for (let y = floor(base - rise); y < base; y++) pixel(x, y, 0.68);
    if (random() < 0.35) pine(x, base - rise + 2, 5 + random() * 33 * slope, 0.11, 3);
  }
  // Sample the whole drawing onto one staggered screen. Average the ink
  // inside each cell, retaining highlights along the ridges and water.
  const spacing = 4.6,
    rowStep = (spacing * Math.sqrt(3)) / 2;
  const print = document.createElement("canvas");
  const scale = 2;
  print.width = W * scale;
  print.height = H * scale;
  const ink = print.getContext("2d");
  ink.scale(scale, scale);
  ink.fillStyle = "#151310";
  ink.fillRect(0, 0, W, H);

  const screen = Array.from({ length: inks.length }, () => new Path2D());
  for (let row = 0; row * rowStep < H + rowStep; row++) {
    const y = row * rowStep;
    for (let x = ((row % 2) * spacing) / 2; x < W + spacing; x += spacing) {
      let sum = 0,
        peak = 0,
        count = 0;
      for (let j = max(0, floor(y) - 1); j <= min(H - 1, floor(y) + 1); j++) {
        for (let k = max(0, floor(x) - 1); k <= min(W - 1, floor(x) + 1); k++) {
          const v = light[j * W + k];
          peak = max(peak, v);
          sum += v;
          count++;
        }
      }
      if (!count || !peak) continue;
      const local = light[Math.min(H - 1, Math.floor(y)) * W + Math.min(W - 1, Math.floor(x))];
      const mean = sum / count;
      const detail = local * 0.68 + mean * 0.32;
      const value = y < horizon ? mix(detail, peak, 0.11) : max(0, detail * 1.08 - 0.6);
      if (value < 0.1) continue;
      const level = clamp(value / 10);
      const tone = min(11, Math.round(1.37 + 0.92 * value));
      const r = spacing * (0.07 + 0.405 * sqrt(level));
      const path = screen[tone];
      path.moveTo(x + r, y);
      path.arc(x, y, r, 0, 2 * PI);
    }
  }
  screen.forEach((path, index) => {
    ink.fillStyle = "#" + inks[index];
    ink.fill(path);
  });

  // Leave room for the title without cutting across the lake.
  const shadow = ink.createRadialGradient(243, 364, 52, 243, 364, 572);
  shadow.addColorStop(0, "#151310b0");
  shadow.addColorStop(0.44, "#15131091");
  shadow.addColorStop(0.75, "#15131047");
  shadow.addColorStop(1, "#15131000");
  ink.fillStyle = shadow;
  ink.fillRect(0, 0, W, H);
  return print;
}
