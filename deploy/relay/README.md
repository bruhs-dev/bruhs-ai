# Private Bruhs relay

The optional relay carries encrypted iroh traffic between native clients.
It observes endpoint IDs, IP addresses, timing and traffic volume. Treat it
as infrastructure with access to that metadata. A relay credential admits
traffic to the relay. Desktop pairing, the pinned key, scopes, expiry and
revocation still govern access to Bruhs. Browsers need a separate reachable
HTTPS origin.

## Run a local check

From the repository root, build the pinned upstream server and exercise it
without public DNS or a real credential. The script needs Docker, Python 3,
OpenSSL, curl, Cargo and previously fetched workspace dependencies.

```sh
docker build -t bruhs-relay:1.7.0-local deploy/relay
BRUHS_RELAY_TEST_IMAGE=bruhs-relay:1.7.0-local BRUHS_RELAY_SLOW_LINK=1 bash deploy/relay/smoke.sh
```

Without the image variable the script runs `iroh-relay` 1.7.0 from PATH.
It generates a disposable CA, server certificate and token, connects over
loopback, tests a bidirectional stream with client IP transports disabled
and checks for explicit authentication denial with a different token.
Only the test build trusts this temporary CA. The optional proxy delays each
read by 37.5 ms plus serialization at 1 Mbit/s. Four crossings add at least
150 ms to a round trip. This stress test cannot reproduce cellular handoffs,
radio loss or background suspension.

## Railway pilot

The Bruhs workspace hosts the **Bruhs Connect** project and one **relay**
replica. Deploy only this directory. The Railway edge terminates TLS for
`relay.bruhs.ai` and forwards HTTP and WebSocket upgrades to port 8080.
The encrypted peer connection and pinned desktop TLS run inside that path.
Use the deployment readiness path `/healthz` with a 90 second timeout,
disable sleeping and restart on failure. Keep one replica because the relay
holds live peer connections in memory. Vercel DNS needs the assigned
`relay` CNAME and `_railway-verify.relay` TXT record. Leave the website,
apex and wildcard untouched.

Set `PORT=8080`, `BRUHS_RELAY_EDGE_TLS=1` and
`BRUHS_RELAY_HOST=relay.bruhs.ai`. Supply `IROH_RELAY_ACCESS_TOKEN`
through Railway's secret input. Generate 32 random bytes encoded as hex.
On each authorized Mac install the same value outside the checkout at
`~/Library/Application Support/Bruhs Connect/relay.bruhs.ai.token`, with
directory mode 0700 and file mode 0600. Never put the token in an app
bundle, pairing link, shell history, logs or version control.

In **Settings → Sharing & access**, select **Remote** under **Phone access**.
Pair on Wi-Fi using a fresh code. The phone saves relay admission with
that computer in Keychain. No Advanced relay entry is necessary. To end
access, revoke the device on the desktop. To remove its saved credentials
also forget that computer on the phone. A lost phone requires rotating
shared relay admission in Railway and on every Mac, restarting the service
and pairing again. Keep this model to a trusted pilot until relay admission
can expire and be revoked per device.

For an authorized live check on a provisioned Mac, use an isolated shell
with tracing disabled. These tests use ephemeral identities and no user
projects or commands.

```sh
set +x
token_file="$HOME/Library/Application Support/Bruhs Connect/relay.bruhs.ai.token"
curl --fail --silent --show-error https://relay.bruhs.ai/healthz
BRUHS_CONNECT_RELAY=https://relay.bruhs.ai/ BRUHS_CONNECT_RELAY_TOKEN="$(cat "$token_file")" \
  cargo test --locked -p bruhs-connect --lib remote_sync_deployed_relay -- --ignored
BRUHS_TEST_ADMISSION="$(cat "$token_file")" \
  cargo test --locked -p bruhs-core --lib remote_sync_deployed_phone -- --ignored
```

To roll back, stop Remote on each desktop, return to **Same network**,
then remove the Railway deployment and just the two pilot DNS records.
Retain unrelated website records.

## Self-managed relay with manual TLS

1. Provision a relay hostname with public DNS and a matching full TLS chain.
   Allow inbound TCP 443 on the relay. The desktop and phone make outbound
   connections. Configure UDP separately if direct connections are desired.
2. Create a private directory **outside this checkout** containing
   `chain.pem`, `key.pem` and a file named `token` generated with
   `openssl rand -hex 32`. Make the directory traversable and files readable
   by the container's UID 65532 only. Keep the private key and token out of
   the image, logs, pairing links and version control.
3. Set `BRUHS_RELAY_HOST` to the hostname alone and `BRUHS_RELAY_SECRETS` to
   the absolute directory path on the deployment host. Validate with
   `docker compose -f deploy/relay/compose.yaml config --quiet`. To publish
   on the approved host, run `docker compose -f deploy/relay/compose.yaml up -d --build`.
   The service maps TCP 443 to 8443. It disables public metrics and address
   discovery, uses a read-only filesystem and drops Linux capabilities.
4. Configure the desktop with `BRUHS_CONNECT_RELAY=https://relay.bruhs.ai/`
   using your hostname, `BRUHS_CONNECT_RELAY_TOKEN` from the private secret
   store and `BRUHS_CONNECT_UDP_PORT` set to an available UDP port.
   Start pinned Bruhs Connect. On the phone open the pairing screen,
   choose **Advanced → Private relay** and save the same HTTPS origin and
   admission token. Pair again after enabling the desktop peer route.
   A native development client may also use the two relay environment
   variables. Saved phone settings take precedence.
5. Test a paired phone with Wi-Fi disabled. Confirm the relay route using
   relay connection logs or network isolation, since a successful request
   alone can also indicate a direct connection. Check live changes, a
   controlled terminal, a network change during a read, and revocation
   while idle. Record time to first verified view and bytes transferred.
   Never log device tokens, terminal text or message contents.

Monitor certificate expiry, relay availability and bandwidth. Restart the
service after replacing TLS files or the admission token and update both
clients when rotating the token. Revoke a lost phone separately on the
desktop. To roll back, choose **Remove relay** on the phone, unset the
relay environment variables and restart the desktop before running `docker compose -f deploy/relay/compose.yaml down`.
