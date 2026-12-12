#!/usr/bin/env bash
# Render the shared Bruhs tile for Windows. Needs rsvg-convert and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bash packaging/render-icon-frames.sh "$work"
magick "$work"/??x??/apps/bruhs.png "$work"/???x???/apps/bruhs.png packaging/windows/AppIcon.ico

# The NSIS finish page uses a 164x314 sidebar.
bash packaging/icons/desktop.sh | rsvg-convert -w 112 -h 112 -o "$work/wizard-icon.png"
magick -size 164x314 xc:'#141210' "$work/wizard-icon.png" -gravity center \
  -composite -alpha off BMP3:packaging/windows/Wizard.bmp
