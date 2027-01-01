# ReviewBee by PatchHive

ReviewBee turns reviewer churn into a concrete pull request checklist. It reads review comments
and review threads, separates actionable feedback from noise, groups similar requests into one
follow-up item, and keeps the result attached to the pull request so authors can see what still
matters.

## Documentation

- Full product doc: [docs/products/review-bee.md](../../docs/products/review-bee.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

> This README is the getting-started entry point. The full product doc carries the API
> reference, technical architecture, complete configuration reference, monitoring, deployment,
> and troubleshooting.

### Where to find what

| If you need… | See in the full doc |
| --- | --- |
| API endpoints and request/response shapes | `#api-endpoints` |
| Service layout and dependencies | `#technical-architecture` |
| Every configuration variable | `#configuration` |
| Health checks and metrics | `#monitoring--observability` |
| Production deployment steps | `#deployment` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- fetch reviews and review threads for a target pull request
- keep the actionable parts and collapse repetition
- cluster feedback into a concrete checklist
- track what still appears unresolved
- optionally maintain a single GitHub comment with the current checklist
- refresh from signed webhooks when review activity changes

## Current Analysis Scope

ReviewBee currently checks pull request review state, not the pull request diff itself. It fetches
PR metadata, formal reviews, and review threads, then uses deterministic heuristics to turn
actionable reviewer comments into checklist items.

When ReviewBee reports `clear`, it means it did not find actionable unresolved review feedback in
the available PR review threads. It can also appear while a reviewer's "request changes" is still
active, if that review had no text or the reviewer commented again later
([#139](https://github.com/patchhive/tendwright/issues/139)), so check GitHub's own review
state too. It does not mean the PR is technically safe to merge, CI-clean,
risk-free, or code-reviewed deeply. Merge readiness belongs in MergeKeeper, and code/diff risk
belongs in TrustGate.

Current non-goals:

- inspect PR diffs for code quality
- validate CI/check status
- decide mergeability
- resolve GitHub review threads
- read top-level PR conversation comments
- prove that requested changes were implemented in code

Good next layers (roadmap, not yet built): top-level PR conversation comments, diff-aware context,
CI/check status context, and an explicit handoff to TrustGate.

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products review-bee --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5177`
Backend: `http://localhost:8040`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8040 npm run dev
```

The frontend is built from the shared product page in `packages/ui`.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Shared classic PAT for pull-request review reads. |
| `REVIEW_BEE_GITHUB_TOKEN_RW` | Dedicated classic PAT for maintained checklist comments. With it, webhook runs publish without asking, and other runs publish when `publish_comment` is `true`. |
| `REVIEW_BEE_GITHUB_WEBHOOK_SECRET` | Optional signed webhook secret for review refreshes. |
| `REVIEW_BEE_PUBLIC_URL` | Optional public URL for the link in maintained comments. The link opens ReviewBee, not that exact review. In Tendwright it opens HiveCore. |
| `REVIEW_BEE_API_KEY_HASH` | SHA-256 hash, in hex, of the API key. Required with Docker Compose. Without Docker you can generate the first key on the page. |
| `REVIEW_BEE_SERVICE_TOKEN_HASH` | Service token record, written by `POST /auth/generate-service-token`. A plain SHA-256 hash also works, but such a token can only read `/runs`, not start reviews ([#265](https://github.com/patchhive/tendwright/issues/265)). |
| `REVIEW_BEE_DB_PATH` | SQLite path for review history. |
| `REVIEW_BEE_PORT` | Backend port for split local runs. |
| `RUST_LOG` | Rust logging level. |

ReviewBee works best with a classic GitHub token. Reading pull requests, reviews, and review
threads is enough for the core product loop. Maintained checklist comments need the smallest write
permission that supports PR comment updates in your environment.

## Safety Boundary

ReviewBee is intentionally review-first. It does not edit code, approve pull requests, resolve
review threads, or merge anything. Its job is to make review work easier to understand and easier
to clear.

## HiveCore Fit

HiveCore can surface ReviewBee health, capabilities, run history, and unresolved review pressure.
MergeKeeper uses ReviewBee's result as one input to merge readiness when it is connected, while
ReviewBee keeps owning PR review analysis.

## Standalone Repository

The PatchHive monorepo is the source of truth for ReviewBee development. The standalone
[`patchhive/reviewbee`](https://github.com/patchhive/reviewbee) repository is an exported mirror of
this directory.
