FROM rust:1.98-bookworm AS build
RUN cargo install --locked --version '=1.7.0' --features server --bin iroh-relay iroh-relay
FROM debian:bookworm-slim
COPY --from=build /usr/local/cargo/bin/iroh-relay /usr/local/bin/
COPY --chmod=0555 entrypoint.sh /usr/local/bin/serve-relay
USER 65532:65532
EXPOSE 8443/tcp
ENTRYPOINT ["/usr/local/bin/serve-relay"]
