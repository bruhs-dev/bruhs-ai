import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { execFileSync } from 'node:child_process';

const [source, option, ...extra] = process.argv.slice(2);
if (!source || (option && option !== '--check') || extra.length) {
  throw new Error('Usage: node scripts/theme-presets.mjs <bruhs/packages/ui> [--check]');
}
const lib = join(source, 'src/lib');
const { colors, roles, tones } = JSON.parse(readFileSync(join(lib, 'tokens.json'), 'utf8'));
const { mix, toHex } = await import(pathToFileURL(join(lib, 'oklch.ts')));
const output = new URL('../crates/bruhs-ui/src/theme/presets.rs', import.meta.url);

function color(ref) {
  if (typeof ref === 'string') return colors[ref].hex;
  const [a, b] = ref.mix.map(name => {
    const [l, c, h] = colors[name].oklch;
    return { l, c, h };
  });
  return toHex(mix(a, b, ref.weight));
}

function hover(base, { token, alpha }) {
  const ink = color(token);
  const channel = (hex, i) => parseInt(hex.slice(i, i + 2), 16);
  return '#' + [1, 3, 5].map(i =>
    Math.round(channel(base, i) * (1 - alpha) + channel(ink, i) * alpha)
      .toString(16).padStart(2, '0')
  ).join('');
}

function array(values) {
  return '[' + values.map(hex => hex.replace('#', '0x')).join(', ') + ']';
}

const lines = ['use super::Palette;'];
for (const mode of ['light', 'dark']) {
  const dark = mode === 'dark';
  const role = name => color(roles[name][mode]);
  // Native slots run canvas, raised, card, strong, hover. Dark raises by lightening;
  // light raises to rambutan-50 and steps cards down the longan ramp, as Bruhs Light does.
  const card = dark ? role('surfaceCard') : role('surface');
  const surfaces = dark
    ? [role('canvas'), role('surface'), card, role('surfaceFloating'), hover(card, roles.fillHover[mode])]
    : [role('canvas'), role('surfaceCard'), card, card, hover(card, roles.fillHover[mode])];
  const text = [role('text'), color(dark ? 'rambutan-200' : 'longan-900'),
    color(dark ? 'rambutan-300' : 'longan-800'), role('textSecondary'), role('textTertiary'),
    color(dark ? 'rambutan-600' : 'longan-600')];
  lines.push('', `const fn ${mode}(accent: [u32; 6]) -> Palette {`,
    'Palette {', `surface: ${array(surfaces)},`, `text: ${array(text)},`, 'accent,', '}', '}', '');

  for (const fruit of ['pandan', 'blueberry', 'persimmon', 'mangosteen']) {
    const tone = tones[fruit];
    const step = n => color(`${fruit}-${n}`);
    // Primary controls pair the fill with a canvas-colored label in both modes.
    const accent = [step(dark ? 100 : 900), color(tone.softText[mode]),
      color(tone.ink[mode + 'HighContrast']), color(tone.ink[mode]),
      step(dark ? 500 : 800), step(dark ? 600 : 900)];
    const name = `${fruit}_${mode}`.toUpperCase();
    lines.push(`pub(super) const ${name}: Palette = ${mode}(${array(accent)});`);
  }
}

const rust = execFileSync('rustfmt', ['--edition', '2021'], { input: lines.join('\n'), encoding: 'utf8' });
if (option === '--check') {
  if (readFileSync(output, 'utf8') !== rust) throw new Error('Regenerate the built-in Bruhs palettes.');
} else {
  writeFileSync(output, rust);
}
