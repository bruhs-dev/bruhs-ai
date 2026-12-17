#!/usr/bin/env bash
# Exercise real GTK controls on both display protocols without a live desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p bruhs-peel --example gtk
target=$(cargo metadata --locked --no-deps --format-version=1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
probe="$target/debug/examples/gtk"
export G_DEBUG=fatal-criticals
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe"
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --chat
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --terminal
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --turn-diff
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --setup-copy
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --files
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --inbox
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --permission
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --question
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --boards
GDK_BACKEND=x11 timeout 30s xvfb-run -a -s "-screen 0 1440x900x24" "$probe" --preview

# A headless Weston instance has no keyboard seat. Use its X11 backend on
# a private display, then require the client to connect through Wayland.
xvfb-run -a -s "-screen 0 1600x1000x24" bash -seu -- "$probe" <<'WAYLAND'
export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
export WAYLAND_DISPLAY=peel-checks
weston -B x11-backend.so --width=1440 --height=900 --socket="$WAYLAND_DISPLAY" --idle-time=0 >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; rm -rf "$XDG_RUNTIME_DIR"' EXIT
for _ in {1..100}; do
    if [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]; then
        GDK_BACKEND=wayland timeout 30s "$1"
        GDK_BACKEND=wayland timeout 30s "$1" --chat
        GDK_BACKEND=wayland timeout 30s "$1" --terminal
        GDK_BACKEND=wayland timeout 30s "$1" --turn-diff
        GDK_BACKEND=wayland timeout 30s "$1" --setup-copy
        GDK_BACKEND=wayland timeout 30s "$1" --files
        GDK_BACKEND=wayland timeout 30s "$1" --inbox
        GDK_BACKEND=wayland timeout 30s "$1" --permission
        GDK_BACKEND=wayland timeout 30s "$1" --question
        GDK_BACKEND=wayland timeout 30s "$1" --boards
        GDK_BACKEND=wayland timeout 30s "$1" --preview
        exit 0
    fi
    kill -0 "$server" 2>/dev/null || break
    sleep 0.1
done
cat "$XDG_RUNTIME_DIR/weston.log" >&2
exit 1
WAYLAND
