#!/usr/bin/env bash
# Render the shared Bruhs tile for Windows. Needs rsvg-convert and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bash packaging/render-icon-frames.sh "$work"
magick "$work"/??x??/apps/bruhs.png "$work"/???x???/apps/bruhs.png packaging/windows/AppIcon.ico

# Regenerate the NSIS finish page separately with site/brand/render.sh --art-only.
