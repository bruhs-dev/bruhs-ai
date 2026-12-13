// Render a single frame at the print scale. Finder needs space above the
// drag arrow, so the disk image can position its sun independently.
const land = document.querySelector(".scene");
const weather = document.createElement("canvas");
const face = document.createElement("canvas");
weather.className = "weather";
face.className = "mascot";
land.append(weather, face);

const ctx = weather.getContext("2d");
const { W, H, X, headY, paint } = scenery(ctx, !land.classList.contains("wide"));
weather.width = land.clientWidth * devicePixelRatio;
weather.height = land.clientHeight * devicePixelRatio;
ctx.setTransform(weather.width / W, 0, 0, weather.height / H, 0, 0);
paint(0);
face.style.left = (X / W) * 100 + "%";
face.style.top = land.dataset.y || (headY / H) * 100 + "%";
mascot(face.getContext("2d"))(Number(land.dataset.size), false);

await document.fonts.ready;
if (document.fonts.check("750 20px Neon")) document.title = "ready";
