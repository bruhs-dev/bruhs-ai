// One flat illustration. The light falls off across the disc and an ordered
// dither chooses a single ink for each pixel. Only the face turns.
function makeMascot(canvas, initialDither) {
  const ctx = canvas.getContext("2d");
  const { sin, cos, PI, min, max, round, abs, sqrt, floor } = Math;
  const screen = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  const inks = [
    [64, 27, 18],
    [191, 73, 21],
    [255, 177, 37],
    [250, 218, 94],
    [255, 243, 171],
  ];
  const disc = document.createElement("canvas");
  const print = disc.getContext("2d");
  let dither = initialDither,
    radius = 0,
    center = 0,
    frame = 0,
    last = 0;
  let yaw = 0,
    tilt = 0,
    goalX = 0,
    goalY = 0,
    enabled = false;

  function shadeDisc() {
    const size = round(min(240, max(72, radius / (1 + dither * 1.55))));
    disc.width = disc.height = size;
    const pixels = print.createImageData(size, size);
    for (let j = 0; j < size; j++)
      for (let i = 0; i < size; i++) {
        const x = ((i + 0.5) * 2) / size - 1,
          y = ((j + 0.5) * 2) / size - 1;
        const z = sqrt(max(0, 1 - x * x - y * y));
        const light = max(0, -0.43 * x - 0.48 * y + 0.765 * z);
        const rim = max(0, 0.51 * x + 0.76 * y) * (1 - z) ** 2;
        const intensity = min(4, 0.34 + light * 3.44 + 0.23 * light ** 12 + 2.25 * rim);
        const lower = floor(intensity),
          upper = min(4, lower + 1);
        const threshold = (screen[(i & 3) + 4 * (j & 3)] + 0.5) / 16;
        const mix = intensity - lower;
        const coverage = mix * (1 - dither) + (mix > threshold ? dither : 0);
        const p = 4 * (j * size + i);
        for (let k = 0; k < 3; k++)
          pixels.data[p + k] = inks[lower][k] + (inks[upper][k] - inks[lower][k]) * coverage;
        pixels.data[p + 3] = 255;
      }
    print.putImageData(pixels, 0, 0);
  }

  function render() {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const ca = cos(yaw),
      sa = sin(yaw),
      cb = cos(tilt),
      sb = sin(tilt);
    ctx.save();
    ctx.translate(center + radius * sa * 0.055, center + radius * sb * 0.055);
    ctx.scale(radius, radius);
    ctx.beginPath();
    ctx.arc(0, 0, 1, 0, 2 * PI);
    ctx.clip();
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(disc, -1, -1, 2, 2);
    // Project each short line onto the curved face, with the proportions of
    // the original Bruhs mark. The far ends shorten as the gaze moves.
    function feature(x, y, half, color) {
      ctx.beginPath();
      for (let i = 0; i <= 32; i++) {
        const u = x + half * (i / 16 - 1);
        const depth = sqrt(1 - u * u - y * y);
        const dx = u * ca + (depth * cb - y * sb) * sa;
        const dy = y * cb + depth * sb;
        ctx.lineTo(dx, dy);
      }
      ctx.strokeStyle = color;
      ctx.lineCap = "round";
      ctx.lineWidth = 0.067;
      ctx.stroke();
    }
    feature(-0.34, -0.257, 0.108, "#302720");
    feature(0.34, -0.257, 0.108, "#302720");
    feature(0.023, 0.26, 0.37, "#fc4141");
    ctx.restore();
  }
  function step(now) {
    frame = 0;
    const k = 1 - Math.exp(-(last ? min(64, now - last) : 16) / 70);
    yaw += (goalX - yaw) * k;
    tilt += (goalY - tilt) * k;
    last = now;
    render();
    if (Math.abs(yaw - goalX) + Math.abs(tilt - goalY) > 0.0005) frame = requestAnimationFrame(step);
    else last = 0;
  }
  function aim(x, y) {
    if (!enabled) return;
    goalX = x;
    goalY = y;
    frame ||= requestAnimationFrame(step);
  }
  document.addEventListener(
    "pointermove",
    (event) => {
      if (!enabled || event.pointerType !== "mouse") return;
      const box = canvas.getBoundingClientRect();
      const dx = (event.clientX - box.left - box.width / 2) / box.width;
      const dy = (event.clientY - box.top - box.height / 2) / box.height;
      aim(0.57 * Math.tanh(dx * 1.45), 0.35 * Math.tanh(dy * 1.65));
    },
    { passive: true },
  );
  document.documentElement.addEventListener("pointerleave", () => aim(0, 0));
  window.addEventListener("blur", () => aim(0, 0));
  return {
    setDither(amount) {
      dither = amount;
      if (!radius) return;
      shadeDisc();
      render();
    },
    place(x, y, r, width, canTurn) {
      const size = r * width * 2.3;
      canvas.style.width = size + "px";
      canvas.style.left = x * 100 + "%";
      canvas.style.top = y * 100 + "%";
      canvas.width = canvas.height = round(size * 2);
      center = canvas.width / 2;
      radius = center / 1.15;
      shadeDisc();
      enabled = canTurn;
      render();
    },
    stop() {
      enabled = false;
      cancelAnimationFrame(frame);
      frame = last = goalX = goalY = yaw = tilt = 0;
    },
  };
}
