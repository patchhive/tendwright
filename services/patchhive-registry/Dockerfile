# syntax=docker/dockerfile:1.7

# The public registry: the opt-out list and its page. Build it from the repository's root:
#
#   docker build --file services/patchhive-registry/Dockerfile --tag patchhive-registry .
ARG RUST_IMAGE=rust:1.97.1-bookworm@sha256:77fac8b98f9f46062bb680b6d25d5bcaabfc400143952ebc572e924bcbedc3fa
ARG PLAIN_IMAGE=gcr.io/distroless/cc-debian12:latest@sha256:e5d81ddde149641e2a9ba55be4545bc125c67de07508b03ba4c22e6eb0ded5aa

FROM ${RUST_IMAGE} AS build
WORKDIR /src
# Cargo reads the manifest of every package in the workspace, also of those it does not build.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY packages/ai-local/rust-gateway ./packages/ai-local/rust-gateway
COPY products ./products
COPY services ./services
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=registry-target,target=/target,sharing=locked \
    CARGO_TARGET_DIR=/target cargo build --release --locked -p patchhive-registry \
    && install -D -s /target/release/patchhive-registry /out/patchhive-registry \
    && mkdir -p /out/data

FROM ${PLAIN_IMAGE}
COPY --from=build --chown=10001:10001 /out/data /var/lib/patchhive-registry
COPY --from=build /out/patchhive-registry /usr/local/bin/patchhive-registry
ENV PATCHHIVE_REGISTRY_BIND_ADDR=0.0.0.0:8130 \
    PATCHHIVE_REGISTRY_DB_PATH=/var/lib/patchhive-registry/registry.db
WORKDIR /var/lib/patchhive-registry
USER 10001:10001
VOLUME ["/var/lib/patchhive-registry"]
EXPOSE 8130
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --start-interval=1s \
  CMD ["/usr/local/bin/patchhive-registry", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/patchhive-registry"]
