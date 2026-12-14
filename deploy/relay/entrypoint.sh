#!/bin/sh
# Manual certificates by default. Railway terminates public TLS at its edge.
set -eu
umask 077
: "${BRUHS_RELAY_HOST:?set the public relay hostname}"
case "$BRUHS_RELAY_HOST" in *[!a-zA-Z0-9.-]*|-*|.*) echo 'Invalid relay hostname' >&2; exit 1;; esac
bind=0.0.0.0
if [ "$BRUHS_RELAY_HOST" = localhost ]; then bind=127.0.0.1; fi
public="${BRUHS_RELAY_PUBLIC_PORT:-443}"
case "${BRUHS_RELAY_EDGE_TLS:-0}" in
    1)
        : "${RAILWAY_SERVICE_ID:?edge TLS requires a Railway service}"
        : "${IROH_RELAY_ACCESS_TOKEN:?missing private relay token}"
        port="${PORT:-8080}"
        http="$bind:$port"
        ;;
    0)
        port="${BRUHS_RELAY_PORT:-8443}"
        http=127.0.0.1:0
        cd "${BRUHS_RELAY_SECRETS:-/run/secrets}"
        test -s chain.pem && test -s key.pem || exit 1
        IROH_RELAY_ACCESS_TOKEN=$(cat token)
        ;;
    *) echo 'Invalid TLS mode' >&2; exit 1;;
esac
for n in "$port" "$public"; do
    case "$n" in ''|*[!0-9]*) exit 1;; esac
    [ "$n" -ge 1 ] && [ "$n" -le 65535 ] || exit 1
done
case "$IROH_RELAY_ACCESS_TOKEN" in *[!a-zA-Z0-9_-]*) exit 1;; esac
[ "${#IROH_RELAY_ACCESS_TOKEN}" -ge 32 ] && [ "${#IROH_RELAY_ACCESS_TOKEN}" -le 512 ] || { echo 'A private relay token is required' >&2; exit 1; }
export IROH_RELAY_ACCESS_TOKEN
config=$(mktemp)
cat > "$config" <<EOF
http_bind_addr = "$http"
enable_metrics = false
enable_quic_addr_discovery = false
relay_urls = ["https://$BRUHS_RELAY_HOST:$public/"]
min_protocol_version = "iroh-relay-v3"
access.shared_token = []
[limits]
accept_conn_limit = 40
accept_conn_burst = 80
EOF
if [ "${BRUHS_RELAY_EDGE_TLS:-0}" = 0 ]; then
    cat >> "$config" <<EOF
[tls]
hostname = "$BRUHS_RELAY_HOST"
https_bind_addr = "$bind:$port"
cert_mode = "Manual"
manual_cert_path = "chain.pem"
manual_key_path = "key.pem"
EOF
fi
exec iroh-relay --config-path "$config"
