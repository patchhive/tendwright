# ReleaseSentry by PatchHive

The frontend lives in `frontend/` and targets the
in-process unified-backend route at `/api/products/release-sentry`.

ReleaseSentry checks whether a repo, product, or release candidate is actually ready to ship.
It is the release-readiness layer for PatchHive: not another changelog generator, but the
product that gathers the evidence behind a `ready`, `watch`, or `hold` call before humans or
HiveCore push a release forward.

## Documentation

- Full product doc: [docs/products/release-sentry.md](../../docs/products/release-sentry.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

> This README is the getting-started entry point. The full product doc carries the API
> reference, check logic, technical architecture, complete configuration reference, monitoring,
> deployment, and troubleshooting.

### Where to find what

| If you need… | See in the full doc |
| --- | --- |
| API endpoints and request/response shapes | `#api-endpoints` |
| Check logic and decision scoring | `#check-logic` |
| Service layout and dependencies | `#technical-architecture` |
| Every configuration variable | `#configuration` |
| Health checks and metrics | `#monitoring` |
| Production deployment steps | `#deployment` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- send a release-readiness check through `POST /check/github/release`
- detect changelog/version/tag drift for a target branch, version, or tag
- summarize CI and workflow health for the newest commit of the candidate branch
- detect open release-blocker issues by configurable blocker labels
- run common release-surface checks for manifests, Compose files, and CI/release workflows
- record saved run history through `/history`, `/runs`, and `/runs/:id` for HiveCore
- return a release decision with evidence: `ready`, `watch`, or `hold`

Example request:

```json
{
  "repo": "patchhive/tendwright",
  "branch": "main",
  "target_version": "0.2.0",
  "target_tag": "v0.2.0",
  "changelog_path": "CHANGELOG.md",
  "workflow_run_limit": 20
}
```

## Product Boundary

ReleaseSentry answers release questions:

- Did CI pass on the branch or tag being considered?
- Are there unresolved release blockers?
- Did version, changelog and tag drift apart?

ReleaseSentry does not replace RepoReaper, MergeKeeper, or HiveCore. It sits after
merge-readiness and before shipping.

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products release-sentry --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5184`
Backend: `http://localhost:8120`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8120 npm run dev
```

### Unified Backend Mode

ReleaseSentry's backend logic is exported as a product module and can run inside
`services/patchhive-backend` without a separate product backend process:

```bash
# Terminal 1
PATCHHIVE_PRODUCTS=release-sentry \
PATCHHIVE_BIND_ADDR=127.0.0.1:8100 \
cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2
npm --prefix products/release-sentry/frontend install
npm --prefix products/release-sentry/frontend run dev
```

The API is at `http://localhost:8100/api/products/release-sentry`. The standalone backend is a thin launcher
around the same product module.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT for GitHub reads. Use `public_repo` for public repositories or `repo` for private repositories. |
| `RELEASE_SENTRY_API_KEY_HASH` | Pre-seeded SHA-256 hash, in hex, of the API key. Otherwise generate the first local key from the UI. |
| `RELEASE_SENTRY_SERVICE_TOKEN_HASH` | Pre-seeded SHA-256 hash, in hex, of a service token. Such a token can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)). |
| `RELEASE_SENTRY_DB_PATH` | SQLite path for run history. |
| `RELEASE_SENTRY_DB_POOL_SIZE` | SQLite connection pool size. |
| `RELEASE_SENTRY_PORT` | Backend port for split local runs (default `8120`). |
| `PATCHHIVE_REPO_MEMORY_URL` / `PATCHHIVE_REPO_MEMORY_API_KEY` | Optional RepoMemory context; matching promoted FailGuard lessons become warned release-gate checks, and so does a RepoMemory that does not answer. |
| `RUST_LOG` | Rust logging level. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | Set `true` to allow API-key generation from non-localhost. |

GitHub-backed checks should use the suite-wide classic PAT with `public_repo` for public repositories or `repo` for private repositories. Keep
repository access public-only unless release readiness for private repos is explicitly enabled.

## Safety Boundary

- ReleaseSentry is **read-only** — it recommends, it does not gate. The decision to ship stays with the operator or HiveCore.
- **Validation:** `repo` must match `owner/name` format. `workflow_run_limit` is clamped to 5–100. Empty `branch` falls back to the repository's `default_branch`.
- **Most partial failures are non-fatal.** If releases, tags, CI runs or issues can't be read, the run continues and the error is added to `warnings`. The CI and blocker checks then warn that they could not read them. The release and tag checks warn as if there were none. If the repository itself can't be read, the request fails with 502 and no run is saved.
- **Changelog check** is `warn` (not `block`) when missing.
- **Tag check** passes if no target tag is specified, and also if the tag doesn't exist yet, because the check runs before the release. Only a repository without any tags gets a `warn`.

## HiveCore Fit

ReleaseSentry, like every Tendwright product, is mounted in-process inside `services/patchhive-backend`.
HiveCore dispatches release checks through `POST /check/github/release` with a service token, and reads
run history through `GET /runs` and `GET /runs/:id`. Dispatch needs a token generated via
`POST /auth/generate-service-token`. Capabilities are advertised via `GET /capabilities`.

## Standalone Repository

The PatchHive monorepo is the source of truth for ReleaseSentry development. The standalone
[`patchhive/release-sentry`](https://github.com/patchhive/release-sentry) repository is an
exported mirror of this directory. Outside Docker, generate the first local API key from `http://localhost:5184`.
