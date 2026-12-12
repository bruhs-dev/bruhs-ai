#!/usr/bin/env bash
# Desktop tiles need their own corners. Mobile launchers mask the full square.
set -euo pipefail
cd "$(dirname "$0")"

cat <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
  <defs><clipPath id="tile"><rect width="1024" height="1024" rx="224"/></clipPath></defs>
  <g clip-path="url(#tile)">
SVG
cat master.svg
echo '</g></svg>'
