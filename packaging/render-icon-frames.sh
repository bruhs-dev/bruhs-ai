#!/usr/bin/env bash
# Render fixed-size desktop icons into a hicolor directory tree.
set -euo pipefail
output=${1:?pass the output directory}
artwork_dir=$(cd "$(dirname "$0")" && pwd)

for size in 16 20 24 32 40 48 64 96 128 256; do
  dir="$output/${size}x${size}/apps"
  mkdir -p "$dir"
  bash "$artwork_dir/icons/desktop.sh" | rsvg-convert -w "$size" -h "$size" -o "$dir/bruhs.png"
done
