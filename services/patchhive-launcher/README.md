# patchhive-launcher

`patchhive-launcher` is a small localhost-only helper service for HiveCore. It is only for running
each product as containers of its own. [Tendwright](../../docs/image-distribution.md) runs them all in
one process and doesn't need it.

Its job is intentionally narrow:

- detect whether the PatchHive monorepo and `docker compose` are available
- report product preflight details for compose files, `.env`, suite bootstrap, ports, and running state
- prepare `.env` files for the first stack when needed
- distribute HiveCore's supplied suite bootstrap authority into hardened product `.env` files; the launcher neither generates authority nor writes it back into HiveCore configuration
- pull published GHCR images first, then start products without local builds when images are available
- fail loudly on GHCR pull/start problems unless local build fallback is explicitly enabled
- start, stop, restart, or read recent logs for first-stack products with approved `docker compose` commands

HiveCore remains the brain. The launcher is only the host-control layer that
can touch Docker and local product directories safely from one place.

## Endpoints

- `GET /health`
- `GET /products`
- `POST /products/:slug/start`
- `POST /products/:slug/stop`
- `POST /products/:slug/restart`
- `GET /products/:slug/logs?tail=120`
- `GET /stacks/first`
- `POST /stacks/first/start`
- `POST /stacks/first/stop`
- `GET /stacks/all` — the same answer as `/stacks/first`
- `POST /stacks/all/start-ready` — starts the chosen products that are ready and skips the rest
- `POST /stacks/all/start` — starts nothing unless every chosen product is ready
- `GET /setup/requirements` — which settings each product needs, and which are set
- `POST /setup/env/:slug` — writes a product's `.env`

All but `GET /health` need the launcher's own key in `X-API-Key`. Put that key's SHA-256 hash in
`PATCHHIVE_LAUNCHER_API_KEY_HASH` before you start it.

## Local Run

```bash
cd services/patchhive-launcher
cargo run
```

Default bind:

- `http://127.0.0.1:8210`

Required env:

- `PATCHHIVE_LAUNCHER_API_KEY_HASH`

Optional env:

- `PATCHHIVE_LAUNCHER_BIND_ADDR`
- `PATCHHIVE_LAUNCHER_IMAGE_MODE`
- `PATCHHIVE_LAUNCHER_ALLOW_BUILD_FALLBACK`
- `PATCHHIVE_MONOREPO_ROOT`
- `PATCHHIVE_IMAGE_TAG`
- `PATCHHIVE_IMAGE_PULL_POLICY`
- `PATCHHIVE_DEP_TRIAGE_BACKEND_IMAGE`
- `PATCHHIVE_DEP_TRIAGE_FRONTEND_IMAGE`
- `PATCHHIVE_FLAKE_STING_BACKEND_IMAGE`
- `PATCHHIVE_FLAKE_STING_FRONTEND_IMAGE`
- `PATCHHIVE_MERGE_KEEPER_BACKEND_IMAGE`
- `PATCHHIVE_MERGE_KEEPER_FRONTEND_IMAGE`
- `PATCHHIVE_REFACTOR_SCOUT_BACKEND_IMAGE`
- `PATCHHIVE_REFACTOR_SCOUT_FRONTEND_IMAGE`
- `PATCHHIVE_REPO_MEMORY_BACKEND_IMAGE`
- `PATCHHIVE_REPO_MEMORY_FRONTEND_IMAGE`
- `PATCHHIVE_REPO_REAPER_BACKEND_IMAGE`
- `PATCHHIVE_REPO_REAPER_FRONTEND_IMAGE`
- `PATCHHIVE_REVIEW_BEE_BACKEND_IMAGE`
- `PATCHHIVE_REVIEW_BEE_FRONTEND_IMAGE`
- `PATCHHIVE_SIGNAL_HIVE_BACKEND_IMAGE`
- `PATCHHIVE_SIGNAL_HIVE_FRONTEND_IMAGE`
- `PATCHHIVE_TRUST_GATE_BACKEND_IMAGE`
- `PATCHHIVE_TRUST_GATE_FRONTEND_IMAGE`
- `PATCHHIVE_VULN_TRIAGE_BACKEND_IMAGE`
- `PATCHHIVE_VULN_TRIAGE_FRONTEND_IMAGE`
- `PATCHHIVE_SUITE_BOOTSTRAP_SECRET` (at least 32 characters of machine-random material; HiveCore may supply its encrypted durable authority)
- `RUST_LOG`

Image mode:

- `pull` (default): `docker compose pull`, then `docker compose up -d --no-build`
- `pull-only`: require published images and fail instead of building locally
- `build`: skip image pulls and always build locally

Local build fallback:

- `PATCHHIVE_LAUNCHER_ALLOW_BUILD_FALLBACK=1`: in `pull` mode, fall back to `docker compose up -d --build` when published-image startup fails.
- The default is disabled so clean-machine setup exposes missing GHCR images, auth problems, or bad image names immediately instead of hiding them behind a slow local build.

Suite compose files default to GHCR images tagged by `PATCHHIVE_IMAGE_TAG`
(`main` by default), while still keeping `build:` entries for explicit fallback
and local development.

In pull modes, the launcher sets product image env vars when it runs
`docker compose` so stale product `.env` overrides cannot accidentally resolve
to Docker Hub names like `repo-reaper-frontend:latest`. Intentional image
overrides should be configured on the launcher process with the product-specific
image env vars listed above.

The launcher reports preflight for every non-HiveCore product. Execution is
still gated: start/restart only proceeds when compose, env, Docker, and image
preflight all pass. Future products without published-image declarations will
show `fallback` image status in pull mode until their compose files grow image
refs or the launcher is run with `PATCHHIVE_LAUNCHER_IMAGE_MODE=build`.

## Smoke Check

With the launcher running:

```bash
./scripts/smoke-launcher.sh
```

The smoke script checks health, product preflight, and first-stack readiness without starting containers. To start the first stack too, by pulling its images unless the image mode says `build`:

```bash
PATCHHIVE_SMOKE_START=1 ./scripts/smoke-launcher.sh
```
