// Sundown is a small indexed-color print. Work in light levels first, then
// lay down the individual ink colors with an ordered halftone screen.
function sundown(canvas, weather, download, narrow) {
  const W = narrow ? 720 : 1280,
    H = 756,
    X = narrow ? 360 : 938,
    horizon = 543;
  const background = canvas.getContext("2d");
  const ctx = weather.getContext("2d");
  const { sin, cos, PI, abs, floor, sqrt, max, min, exp, hypot } = Math;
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
  const left = narrow ? 0 : 380;
  // Wisps and banks with a thin sunlit under-edge.
  for (let y = 0; y < horizon; y++) {
    for (let x = left; x < W; x++) {
      const d = x - X,
        distance = hypot(d * 0.81, y - (download ? 458 : 409));
      const halo = max(0, 1 - distance / 325);
      const dusk = max(0, (y - 87) / 415);
      let value = halo ** 1.55 * 5.8 + max(0, 1 - abs(d) / 685) * dusk ** 2 * 7.8;
      const bank = rough(d / 135 + 33, y / 26 + 12);
      const vapor = rough(d / 66 + 27, y / 7 + 13);
      const cloud = bank * 0.77 + vapor * 0.23;
      const opacity = clamp((abs(d) - 77) / 130) * clamp((y - 140) / 120);
      if (cloud > 0.54) {
        const edge = clamp((0.6 - cloud) * 16);
        value += opacity * (edge * 1.9 - 1.25);
      }
      if (vapor > 0.68) value += opacity * 0.86;
      pixel(x, y, max(0, value));
    }
  }
  seed = 411;

  // Plan the silhouette by hand. Sample the snow and the rock strata along
  // the downhill direction so that each peak has its own eroded faces.
  function ridge(points, layer, base, snow) {
    let segment = 1;
    const shape = [];
    for (let x = left; x < W; x++) {
      const d = x - X;
      while (d > points[segment][0]) segment++;
      const [a, b] = points[segment - 1],
        [u, v] = points[segment];
      const peak = mix(b, v, clamp((d - a) / (u - a)));
      const faults = (rough(x / 29, layer * 73) - 0.5) * 37 + (noise(x / 3, layer * 8) - 0.5) * 6;
      shape[x] = floor(peak + faults);
    }
    for (let x = left; x < W; x++) {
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
        const across = min(W - 12, max(left + 12, x + floor(dir * t * 0.25)));
        const angle = (dir * (shape[across + 10] - shape[across - 10])) / 22;
        const faces = angle * 0.22 + 1.1 * ridge + 0.73 * cut - 0.94;
        const highlight = clamp((faces + 0.16) * 2.4) * clamp(1 - t / 114);
        const ice = clamp((faces + 0.08 - t / 135) * 4) * clamp(1 - t / 92);
        light[i] =
          base + glow * 1.86 + highlight * snow * 0.63 + ice * snow * 0.83 + cut * 0.6 + t * 0.004;
      }
    }
  }
  ridge(
    [
      [-700, 432],
      [-340, 390],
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
    3,
    3.05,
  );
  ridge(
    [
      [-700, 500],
      [-412, 461],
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
    1.5,
    3.02,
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
          if (lit && side < 0 && k > reach * 0.75 && random() > 0.6) pixel(u, py - needle * 0.7, lit);
        }
      }
    }
  }
  function forest(baseline, angle, height, tone, offset) {
    for (let x = left; x < W; x++) {
      const d = x - X;
      const top = floor(baseline - abs(d + offset) * angle + 37 * (rough(x / 113, offset) - 0.5));
      if (top > horizon) continue;
      const value = tone + exp(-abs(d) / 96) * 0.99;
      for (let y = top; y < horizon; y++) pixel(x, y, value + (0.46 * (y - top)) / (horizon - top));
      if (random() > 0.58) pine(x, top + 3, height * (0.36 + random() * 0.8), value);
    }
  }
  forest(538, 0.245, 16, 1.9, 18);
  forest(553, 0.22, 31, 0.89, -45);
  forest(584, 0.35, 57, 0.24, 37);

  // Fold the shore and sky into the water. Horizontal displacement grows
  // toward the viewer, breaking the reflected light into longer ripples.
  for (let y = horizon; y < H; y++) {
    const depth = y - horizon,
      t = depth / (H - horizon);
    const waviness = 1 + t * 3.5;
    for (let x = left; x < W; x++) {
      const phase = noise(x / (6 * waviness), y * 1.27);
      const offset = (phase - 0.5) * 38 * waviness;
      const dx = x - X + offset * 0.63;
      const reflection =
        light[floor(horizon - 1 - depth * 0.72) * W + min(W - 1, max(0, floor(x + offset)))];
      const streak = clamp(1 - abs(dx) / (55 + t * 92));
      const glint = noise(x / (11 * waviness) + 9, y * 1.91);
      const specular = clamp((glint + streak * 0.62 - 0.88) * 4);
      const v = 0.44 + reflection * 0.56 + phase * 0.75 + streak * 2.7 + specular * 4.1 - t * 2.45;
      pixel(x, y, v);
    }
  }
  // A few swallows lead the eye back toward the sun.
  for (const [dx, y, r] of [
    [-181, 308, 7],
    [-202, 298, 4],
    [-227, 316, 5],
    [197, 275, 7],
    [212, 261, 4],
  ]) {
    const x = X + dx;
    for (let j = -r; j <= r; j++) pixel(x + j, y - abs(j) * 0.91 + j * j * 0.055, 0);
  }
  // Nearby promontories, with two uneven slopes framing the water.
  for (let x = left; x < W; x++) {
    const d = x - X;
    const coast = d < 0 ? 784 + (d + 79) * 0.62 : 771 - (d - 59) * 0.57;
    const y = floor(coast + (rough(x / 73, 93) - 0.5) * 54 + (noise(x / 6) - 0.5) * 6);
    if (y >= H) continue;
    for (let j = y; j < H; j++) pixel(x, j, 0);
    if ((d < -174 || d > 240) && random() > 0.78) pine(x, y + 7, 30 + random() * 73, 0);
  }
  // Cabin and deck. Square windowpanes catch the last of the sunset.
  const bx = X + 148,
    by = 617;
  function block(dx, dy, width, height, value) {
    for (let j = 0; j < height; j++)
      line(bx + dx, by + dy + j, bx + dx + width - 1, by + dy + j, value);
  }
  block(-3, 19, 86, 55, 0);
  block(65, -15, 7, 34, 0);
  for (let i = 0; i <= 35; i++) {
    block(-15 + i, 22 - i, 110 - 2 * i, 1, 0);
    pixel(bx - 15 + i, by + 21 - i, 5);
    pixel(bx + 54 + i, by + 21 - i, 2);
  }
  for (let i = 0; i < 5; i++) {
    block(1 + i * 8, 29, 6, 18, 7);
    block(1 + i * 8, 29, 6, 12, 9);
  }
  block(57, 30, 12, 15, 8);
  block(62, 30, 2, 15, 0);
  block(57, 36, 12, 2, 0);
  block(-21, 55, 110, 5, 0);
  block(-21, 47, 22, 2, 0);
  for (let i = 0; i < 6; i++) block(-21 + i * 11, 48, 2, 52, 0);
  for (let i = 0; i < 46; i++) {
    const x = bx + 68 + sin(i / 8) * 6 + i * 0.35;
    for (let k = 0; k < 6; k++) if (random() > i / 48) pixel(x + k, by - 17 - i, 2);
  }
  for (let j = 0; j < 380; j++) {
    const x = X - 358 + random() * 717;
    if (abs(x - X) < 111) continue;
    const y = H - random() * 21;
    line(x, y, x + (random() - 0.5) * 13, y - random() * 19, random() * 0.86);
  }
  // Sample the whole drawing onto one staggered screen. Average the ink
  // inside each cell, retaining small bright details like stars and windowpanes.
  const spacing = narrow ? 5.15 : 4.6,
    rowStep = (spacing * Math.sqrt(3)) / 2;
  const print = document.createElement("canvas");
  const scale = 2;
  print.width = W * scale;
  print.height = H * scale;
  const ink = print.getContext("2d");
  ink.scale(scale, scale);
  ink.fillStyle = "#151310";
  ink.fillRect(0, 0, W, H);
  const ripples = [];
  const screen = Array.from({ length: inks.length }, () => new Path2D());
  const headY = download ? 371 : 296,
    headR = download ? 126 : 142;
  for (let row = 0; row * rowStep < H + rowStep; row++) {
    const y = row * rowStep;
    for (let x = ((row % 2) * spacing) / 2; x < W + spacing; x += spacing) {
      if (x < left) continue;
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
      const shade = narrow ? 1 : clamp((x - 503 + 0.12 * (y - 510)) / 232);
      const distance = hypot(x - X, y - headY);
      const occlusion = 0.1 + 0.9 * clamp((distance / headR - 0.93) * 5.2);
      const local = light[Math.min(H - 1, Math.floor(y)) * W + Math.min(W - 1, Math.floor(x))];
      const mean = sum / count;
      const detail = local * 0.68 + mean * 0.32;
      const v = y < horizon ? mix(detail, peak, 0.11) : max(0, detail * 1.08 - 0.6);
      const value = v * shade * shade * occlusion;
      if (value < 0.1) continue;
      const level = clamp(value / 10);
      const tone = min(11, Math.round(1.37 + 0.92 * value));
      const r = spacing * (0.07 + 0.405 * sqrt(level));
      const path = screen[tone];
      path.moveTo(x + r, y);
      path.arc(x, y, r, 0, 2 * PI);
      if (y > horizon && abs(x - X) < 102 && value > 3 && random() < 0.15) {
        ripples.push({ x, y, r, phase: field[floor(y)] * 6.28 + x * 0.065, speed: 1.6 + random() });
      }
    }
  }
  screen.forEach((path, index) => {
    ink.fillStyle = "#" + inks[index];
    ink.fill(path);
  });
  // Roof lines use the same round screen at a finer pitch.
  function thread(x, y, u, v, color, radius) {
    const count = Math.ceil(hypot(x - u, y - v) / (radius * 2.7));
    ink.fillStyle = color;
    ink.beginPath();
    for (let j = 0; j <= count; j++) {
      const dx = mix(x, u, j / count),
        dy = mix(y, v, j / count);
      ink.moveTo(dx + radius, dy);
      ink.arc(dx, dy, radius, 0, 2 * PI);
    }
    ink.fill();
  }
  thread(bx - 15, by + 21, bx + 19, by - 13, "#d76d2a", 0.82);
  thread(bx + 19, by - 13, bx + 54, by + 21, "#7b381d", 0.82);
  // Twinkle independently. Keep the bright stars outside the face and text.
  const stars = [];
  for (let i = 0; i < 230; i++) {
    const x = narrow ? random() * W : 290 + random() * (W - 290);
    const y = 21 + random() * 321;
    if (!narrow && ((x < X - 273 && y > 146) || (x > X - 170 && y < 104))) continue;
    if (hypot(x - X, y - headY) < headR + 23) continue;
    stars.push({
      x,
      y,
      r: 0.55 + random() ** 2 * 1.1,
      phase: random() * 2 * PI,
      speed: 0.75 + random() * 2.1,
    });
  }
  const sparks = [
    [-248, 135],
    [-165, 202],
    [185, 166],
    [276, 243],
    [-210, 293],
    [-39, 124],
    [92, 116],
    [235, 320],
  ];
  if (download) sparks.push([-84, 202], [72, 187]);
  function point(x, y, r) {
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, 2 * PI);
  }
  function sparkle(x, y, size) {
    ctx.beginPath();
    point(x, y, size * 0.31);
    for (const sign of [-1, 1]) {
      for (let j = 1; j <= 3; j++) {
        const r = size * (0.22 - j * 0.042);
        point(x + sign * j * size * 0.29, y, r);
        point(x, y + sign * j * size * 0.4, r);
      }
    }
    ctx.fill();
  }
  // Each trail narrows toward its tail. A few hot flecks linger behind it.
  function comet(x, y, length, slope, t) {
    if (t < 0 || t >= 1) return;
    const travel = t * length;
    const strength = min(1, t * 5, (1 - t) * 4);
    const head = x - travel;
    const height = y + travel * slope;
    const tail = min(travel, length * 0.52);
    for (let i = 0; i < tail; i += 1.8) {
      const f = 1 - i / tail;
      ctx.globalAlpha = strength * f;
      ctx.fillStyle = f > 0.82 ? "#fff2c2" : "#ff9a40";
      ctx.beginPath();
      point(head + i, height - i * slope, 0.48 + 1.46 * f);
      if (i % 9 < 1.8) point(head + i, height - i * slope + sin(i * 13) * 6, 0.94);
      ctx.fill();
    }
    ctx.globalAlpha = strength;
    ctx.fillStyle = "#fff3c9";
    sparkle(head, height, 5);
  }
  function sky(time) {
    ctx.fillStyle = "#ffd69a";
    for (const star of stars) {
      const pulse = 0.5 + 0.5 * sin(star.phase + time * star.speed);
      ctx.globalAlpha = 0.2 + 0.75 * pulse;
      ctx.beginPath();
      point(star.x, star.y, star.r * (0.66 + 0.5 * pulse));
      ctx.fill();
    }
    sparks.forEach(([dx, y], i) => {
      const pulse = 0.5 + 0.5 * cos(time * (1.6 + i * 0.12) + i * 4);
      ctx.fillStyle = i % 3 ? "#ffbf68" : "#ffecac";
      ctx.globalAlpha = 0.48 + 0.52 * pulse;
      sparkle(X + dx, y, 3.5 + 4.2 * pulse);
    });
    comet(X - 102, 103, 166, 0.76, ((time + 0.98) % 8.4) / 1.52);
    comet(X + 342, 133, 165, 0.62, ((time + 4.8) % 8.4) / 1.34);
    comet(X + 83, 104, 172, 0.24, ((time + 7.8) % 12.6) / 1.65);
    ctx.globalAlpha = 1;
  }

  // A pine is a set of boughs along a bending trunk. Cache the branches
  // and their sunset-facing needle tips, then move only their attachment points.
  function spruce(dx, height, base) {
    const side = dx < 0 ? 1 : -1;
    const count = floor(height / 11);
    const boughs = [];
    for (let j = 0; j < count; j++) {
      const f = (j + 0.3) / count;
      const shape = new Path2D(),
        lights = new Path2D(),
        needles = new Path2D();
      for (const sign of [-1, 1]) {
        const span = (0.02 + f * 0.163) * height * (0.68 + 0.4 * random());
        const drop = span * (0.37 + 0.35 * random());
        shape.moveTo(0, -6);
        for (let i = 0; i <= span; i += 2) {
          const a = i / span;
          const dy = drop * a - 3 - (0.2 + random()) * (1 - a * 0.75) * (6 + height * 0.019);
          shape.lineTo(sign * i, dy);
          if (random() < (sign === side ? 0.72 : 0.12)) {
            const path = sign === side && a > 0.52 && random() < 0.34 ? lights : needles;
            const py = dy + random() * 4;
            path.moveTo(sign * i + 1, py);
            path.arc(sign * i, py, 0.62 + random() * 0.86, 0, PI * 2);
          }
        }
        for (let i = span; i >= 0; i -= 2)
          shape.lineTo(sign * i, drop * (i / span) + random() * 5 + 3 + (1 - i / span) * 10);
        shape.closePath();
      }
      boughs.push({ shape, lights, needles, h: height * (1 - f * 0.84) });
    }
    return { x: X + dx, base, height, boughs };
  }
  const pines = [
    [-247, 245, 676],
    [-170, 158, 702],
    [-321, 222, 688],
    [244, 274, 670],
    [194, 153, 607],
    [324, 197, 597],
    [-291, 382, 780],
    [-208, 245, 759],
    [-139, 147, 769],
    [304, 442, 781],
    [263, 281, 755],
    [126, 141, 778],
  ].map((args) => spruce(...args));
  function drawPines(time) {
    for (const { x, base, height, boughs } of pines) {
      const gust = time * 1.27 - x * 0.012;
      const wind = 0.026 * sin(gust) + 0.012 * sin(2.34 * gust + height);
      const bend = (h) => (wind * h * h) / height;
      ctx.beginPath();
      ctx.moveTo(x, base);
      ctx.quadraticCurveTo(x, base - height / 2, x + bend(height), base - height);
      ctx.strokeStyle = "#110f0e";
      ctx.lineWidth = height * 0.013;
      ctx.stroke();
      for (const { shape, lights, needles, h } of boughs) {
        ctx.save();
        ctx.translate(x + bend(h), base - h);
        ctx.rotate((wind * h) / height + 0.026 * sin(gust * 2 + h * 0.06));
        ctx.fillStyle = "#110f0e";
        ctx.fill(shape);
        ctx.fillStyle = "#513021";
        ctx.fill(needles);
        ctx.fillStyle = "#bb5727";
        ctx.fill(lights);
        ctx.restore();
      }
    }
  }

  function restore() {
    const ratio = min(2, devicePixelRatio);
    weather.width = canvas.width = Math.round(canvas.clientWidth * ratio);
    weather.height = canvas.height = Math.round(canvas.clientHeight * ratio);
    background.imageSmoothingQuality = "high";
    background.drawImage(print, 0, 0, canvas.width, canvas.height);
    ctx.setTransform(canvas.width / W, 0, 0, canvas.height / H, 0, 0);
  }
  restore();
  function paint(time) {
    ctx.clearRect(0, 0, W, H);
    sky(time);
    ctx.fillStyle = "#fff1ae";
    ctx.beginPath();
    for (const { x, y, r, phase, speed } of ripples) {
      const s = r * max(0, sin(phase + time * speed));
      if (s < 0.5) continue;
      ctx.moveTo(x + s, y);
      ctx.arc(x, y, s, 0, 2 * PI);
    }
    ctx.fill();
    drawPines(time);
  }
  return { paint, restore, x: X / W, y: headY / H, r: headR / W };
}

// Parallel dot rows bend around the center of the composition.
function signal(canvas, download) {
  const c = canvas.getContext("2d", { willReadFrequently: true });
  const scale = Math.min(devicePixelRatio, 2);
  const width = canvas.clientWidth,
    height = canvas.clientHeight;
  canvas.width = width * scale;
  canvas.height = height * scale;
  c.scale(scale, scale);
  const colors = ["#39211a", "#612b1b", "#8f371d", "#bc4b21", "#ee702e", "#ff9e50", "#ffcf80"];
  const spacing = Math.max(5, width / 185);
  for (let row = 0; row < 69; row++) {
    const t = row / 68;
    for (let i = -2; i < width / spacing + 2; i++) {
      const x = (i + 0.5 * (row % 2)) * spacing;
      const a = x / width;
      const wave = Math.sin(a * 8.2 - 1.15 + t * 3.5);
      const sweep = Math.cos(a * 5.7 + 1.3 + t * 3.4);
      const curve = 0.42 + 0.16 * wave + 0.1 * sweep + t * 0.42;
      const y = height * (curve + (download ? -0.16 : 0.015));
      const edge = Math.abs(a - 0.5) * 2;
      const heat = Math.max(0, 1 - Math.abs(t - 0.39) * 1.7);
      const power =
        heat *
        Math.min(1, edge ** 2 * (download ? 2.15 : 2.9)) *
        (0.82 + 0.18 * Math.cos(t * 12 + a * 12));
      const r = spacing * 0.47 * power * (width <= 660 && download ? 0.78 : 1);
      if (r < 0.28) continue;
      c.beginPath();
      c.arc(x, y, r, 0, Math.PI * 2);
      c.fillStyle = colors[Math.min(6, Math.floor(power * 7))];
      c.fill();
    }
  }
}
