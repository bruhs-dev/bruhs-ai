type Light = { x: number; y: number; r: number; phase: number; speed: number };

// The sky, lake and trees use the same coordinates as the two landscape prints.
export function scenery(ctx: CanvasRenderingContext2D, narrow: boolean, download: boolean) {
  const { sin, cos, PI, min, max, floor, hypot } = Math;
  const W = narrow ? 720 : 1280,
    H = 756,
    X = narrow ? 360 : 938;
  const headY = download ? 371 : 296,
    headR = download ? 126 : 142;
  let seed = 1325;
  function random() {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  }
  const ripples: Light[] = [];
  for (let i = 0; i < 280; i++) {
    const y = 547 + floor(random() * 50) * 4;
    const dx = (random() - 0.5) * (80 + (y - 547) * 0.6);
    ripples.push({
      x: X + dx,
      y,
      r: 0.6 + random() * 1.55,
      phase: sin(y) * 3 + dx * 0.065,
      speed: 1.6 + random(),
    });
  }
  // Twinkle independently. Keep the bright stars outside the face and text.
  const stars: Light[] = [];
  for (let i = 0; i < 230; i++) {
    const x = narrow ? random() * W : W * 0.5 + random() * W * 0.5;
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
  const sparks: [number, number][] = [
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
  function point(x: number, y: number, r: number) {
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, 2 * PI);
  }
  function sparkle(x: number, y: number, size: number) {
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
  function comet(x: number, y: number, length: number, slope: number, t: number) {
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
  function sky(time: number) {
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
  function spruce(dx: number, height: number, base: number) {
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
  const pines = (
    [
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
    ] as const
  ).map(([dx, height, base]) => spruce(dx, height, base));
  function drawPines(time: number) {
    for (const { x, base, height, boughs } of pines) {
      const gust = time * 1.27 - x * 0.012;
      const wind = 0.026 * sin(gust) + 0.012 * sin(2.34 * gust + height);
      const bend = (h: number) => (wind * h * h) / height;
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

  function paint(time: number) {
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

  return { paint, W, H, X, headY, headR };
}
