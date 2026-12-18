#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
umask 077
work=$(mktemp -d)
cleanup() {
    for child in "${proxy:-}" "${pid:-}"; do
        if [ -n "$child" ]; then kill "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; fi
    done
    if [ -n "${container:-}" ]; then docker rm -f "$container" >/dev/null || true; fi
    rm -rf "$work"
}
trap cleanup EXIT
export BRUHS_RELAY_HOST=localhost BRUHS_RELAY_SECRETS="$work" TMPDIR="$work"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
export BRUHS_RELAY_PORT="$port" BRUHS_RELAY_PUBLIC_PORT="$port" BRUHS_CONNECT_RELAY="https://localhost:$port/"
openssl rand -hex 32 > "$work/token"
BRUHS_CONNECT_RELAY_TOKEN="$(cat "$work/token")"
export BRUHS_CONNECT_RELAY_TOKEN
openssl req -newkey rsa:2048 -nodes -x509 -days 1 -subj /CN=local-test-ca -keyout "$work/root.key" -out "$work/root.pem" 2>/dev/null
openssl req -newkey rsa:2048 -nodes -subj /CN=localhost -keyout "$work/key.pem" -out "$work/request" 2>/dev/null
printf '%s\n' 'subjectAltName=DNS:localhost' 'basicConstraints=CA:FALSE' 'extendedKeyUsage=serverAuth' > "$work/ext"
openssl x509 -req -in "$work/request" -CA "$work/root.pem" -CAkey "$work/root.key" -CAcreateserial -days 1 -extfile "$work/ext" -out "$work/chain.pem"
export BRUHS_TEST_RELAY_CA="$work/ca.der"
openssl x509 -in "$work/root.pem" -outform DER -out "$BRUHS_TEST_RELAY_CA"
if [ -n "${BRUHS_RELAY_TEST_IMAGE:-}" ]; then
    # Share just the disposable test inputs under the private temporary directory.
    mkdir "$work/mount"
    cp "$work"/{chain.pem,key.pem,token} "$work/mount"
    chmod 755 "$work/mount"
    chmod 444 "$work/mount"/*
    container=$(docker run --detach --read-only --cap-drop ALL --security-opt no-new-privileges \
      --tmpfs /tmp:mode=1777,size=1m -v "$work/mount:/run/secrets:ro" \
      -p "127.0.0.1:$port:8443" -e BRUHS_RELAY_HOST=relay.invalid -e BRUHS_RELAY_PUBLIC_PORT="$port" "$BRUHS_RELAY_TEST_IMAGE")
else
    sh deploy/relay/entrypoint.sh >"$work/log" 2>&1 &
    pid=$!
fi
for i in {1..80}; do
    if curl --silent --noproxy '*' --max-time 1 --cacert "$work/root.pem" "$BRUHS_CONNECT_RELAY" >/dev/null; then break; fi
    if [ "$i" = 80 ]; then
        if [ -n "${container:-}" ]; then docker logs "$container"; else cat "$work/log"; fi
        exit 1
    fi
    sleep 0.1
done
if [ "${BRUHS_RELAY_SLOW_LINK:-0}" = 1 ]; then
    python3 deploy/relay/slow_link.py "$port" > "$work/port" &
    proxy=$!
    for i in {1..60}; do
        if [ -s "$work/port" ]; then break; fi
        sleep 0.1
    done
    test -s "$work/port"
    BRUHS_CONNECT_RELAY="https://localhost:$(cat "$work/port")/"
    export BRUHS_CONNECT_RELAY
fi
cargo test --locked --offline -p bruhs-connect --lib remote_sync_authenticated_relay -- --ignored
