# syntax=docker/dockerfile:1.7

# One build for the suite and for each standalone product. docker/bake.hcl lists the
# images; docs/image-distribution.md explains the design.
ARG RUST_IMAGE=rust:1.97.1-bookworm@sha256:77fac8b98f9f46062bb680b6d25d5bcaabfc400143952ebc572e924bcbedc3fa
ARG NODE_IMAGE=node:24-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202
# What the finished images run on. A scheduled rebuild uses the newest of each tag instead
# (scripts/release/fresh-bases.mjs).
ARG PLAIN_IMAGE=gcr.io/distroless/cc-debian12:latest@sha256:e5d81ddde149641e2a9ba55be4545bc125c67de07508b03ba4c22e6eb0ded5aa
ARG GIT_IMAGE=debian:bookworm-slim@sha256:7b140f374b289a7c2befc338f42ebe6441b7ea838a042bbd5acbfca6ec875818
ARG BASE=base-plain

FROM ${RUST_IMAGE} AS engine
ARG FEATURES
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY packages/ai-local/rust-gateway ./packages/ai-local/rust-gateway
COPY products ./products
COPY services ./services
# The binary replaces /target/release/patchhive-backend on each build, so copy it out
# under the same lock.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/target,sharing=locked \
    CARGO_TARGET_DIR=/target cargo build --release --locked \
      -p patchhive-backend --bin patchhive-backend \
      --no-default-features --features "${FEATURES}" \
    && install -D -s /target/release/patchhive-backend /out/patchhive-backend \
    && mkdir -p /out/data

FROM ${NODE_IMAGE} AS web
WORKDIR /src
COPY package.json package-lock.json ./
COPY packages ./packages
COPY products ./products
RUN --mount=type=cache,target=/root/.npm npm ci --no-audit --no-fund
# HOME_APP is served at /, and each of APPS at /apps/<slug>/. With HiveCore as its home, the
# image is Tendwright, and its pages share one sign-in.
ARG HOME_APP
ARG APPS=""
RUN set -e; \
    page() { \
      api="/api/products/$1"; [ "$1" != hive-core ] || api=""; \
      tendwright=""; [ "${HOME_APP}" != hive-core ] || tendwright=true; \
      (cd "products/$1/frontend" \
        && VITE_TENDWRIGHT="$tendwright" VITE_API_URL="$api" npx vite build --base="$2" --outDir "/web$2" --emptyOutDir); \
    }; \
    page "${HOME_APP}" /; \
    for app in ${APPS}; do page "$app" "/apps/$app/"; done

# Most products run no other program.
FROM ${PLAIN_IMAGE} AS base-plain

# RepoReaper, RefactorScout and the suite run git.
FROM ${GIT_IMAGE} AS base-git
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git libssl3 \
    && rm -rf /var/lib/apt/lists/*

FROM ${BASE} AS image
ARG PRODUCTS
# RefactorScout normally scans only for callers on the same machine, and in a container
# nobody is. Keep both of its settings: without /checkouts it would read the data folder.
COPY --from=web /web /web
COPY --from=engine --chown=10001:10001 /out/data /var/lib/patchhive
COPY --from=engine /out/patchhive-backend /usr/local/bin/patchhive-backend
ENV PATCHHIVE_BIND_ADDR=0.0.0.0:8100 \
    PATCHHIVE_DB_PATH=/var/lib/patchhive/patchhive.db \
    PATCHHIVE_ENV_FILE=/var/lib/patchhive/patchhive.env \
    PATCHHIVE_ENV_FILE_CREATE=true \
    PATCHHIVE_SETUP_CODE_IN_LOG=true \
    PATCHHIVE_WEB_DIR=/web \
    PATCHHIVE_PRODUCTS=${PRODUCTS} \
    REFACTOR_SCOUT_ALLOWED_ROOTS=/checkouts \
    REFACTOR_SCOUT_ALLOW_REMOTE_FS=true
WORKDIR /var/lib/patchhive
USER 10001:10001
VOLUME ["/var/lib/patchhive"]
EXPOSE 8100
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --start-interval=1s \
  CMD ["/usr/local/bin/patchhive-backend", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/patchhive-backend"]
