#!/usr/bin/env bash
# Keep the Mac Dock inset out of phone icons and the web manifest fallback.
set -euo pipefail
cd "$(dirname "$0")/../.."
source_svg=packaging/icons/master.svg
rsvg-convert -w 512 -h 512 "$source_svg" -o crates/bruhs-server/src/routes/coordination/icon-512.png
rsvg-convert -w 1024 -h 1024 "$source_svg" -o mobile-expo/assets/icon.png
# Android masks the central 72 dp of a 108 dp adaptive icon.
rsvg-convert --page-width 1080 --page-height 1080 --left 180 --top 180 \
  -w 720 -h 720 "$source_svg" -o mobile-expo/assets/adaptive-icon.png
