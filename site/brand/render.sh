#!/bin/sh
# Regenerate the launcher exports, social card and desktop installer art.
set -eu
cd "$(dirname "$0")/.."
if [ "${1:-}" != "--art-only" ]; then
  bash ../packaging/icons/desktop.sh > public/favicon.svg
  rsvg-convert -w 180 -h 180 ../packaging/icons/master.svg -o public/apple-touch-icon.png
  if [ "${1:-}" = "--icons-only" ]; then exit 0; fi
fi

CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
node brand/compose.mjs "$WORK"
render() {
  "$CHROME" --headless=new --hide-scrollbars --user-data-dir="$WORK/chrome" \
    --force-device-scale-factor="$2" --window-size="$3" --virtual-time-budget=4000 \
    --screenshot="$WORK/$1-$2.png" --dump-dom "file://$WORK/$1.html" >"$WORK/dom" 2>"$WORK/chrome.log" || {
      cat "$WORK/chrome.log" >&2
      exit 1
    }
  grep -q "<title>ready</title>" "$WORK/dom" || { echo "Failed to render $1" >&2; exit 1; }
}

# The card uses the same full-width, double-density print as the site.
render wide 1 2560,1512
magick "$WORK/wide-1.png" -define webp:lossless=true -define webp:method=6 public/sundown/wide.webp
render vertical 1 1440,2880
magick "$WORK/vertical-1.png" -define webp:lossless=true -define webp:method=6 public/sundown/vertical.webp
render og 1 1200,630
render dmg 1 640,420
render dmg 2 640,420
# Chrome has a minimum window width. Crop the sidebar from a larger viewport.
render windows 2 640,420
magick "$WORK/windows-2.png" -crop 328x628+0+0 +repage -resize 164x314 -alpha off -depth 8 BMP3:"$WORK/Wizard.bmp"
# Encode the densities separately so both representations measure 640 × 420 pt.
magick "$WORK/dmg-1.png" -units PixelsPerInch -density 72 "$WORK/1x.tiff"
magick "$WORK/dmg-2.png" -units PixelsPerInch -density 144 "$WORK/2x.tiff"
magick "$WORK/1x.tiff" "$WORK/2x.tiff" -compress Zip "$WORK/dmg-background.tiff"

# Check the finished TIFF. Some encoders reset the second frame to 72 dpi.
frames=$(magick identify -format '%wx%h@%xx%y %U|' "$WORK/dmg-background.tiff")
if [ "$frames" != "640x420@72x72 PixelsPerInch|1280x840@144x144 PixelsPerInch|" ]; then
  echo "Unexpected Finder background sizes: $frames" >&2
  exit 1
fi
cp "$WORK/dmg-background.tiff" ../packaging/macos/
cp "$WORK/Wizard.bmp" ../packaging/windows/
cp "$WORK/og-1.png" public/og.png
echo "Wrote the Sundown social card and installer artwork"
