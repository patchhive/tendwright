# RepoReaper by PatchHive

RepoReaper autonomously fixes selected repository issues and opens validated pull requests.

It is PatchHive's outbound contribution product: a multi-agent system that finds promising issues, selects likely code targets, generates patches, reviews and refines those patches, runs validation, and then opens a pull request when the result clears its gates.

## Documentation

- Full product doc: [docs/products/repo-reaper.md](../../docs/products/repo-reaper.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

> This README is the getting-started entry point. The full product doc carries the API reference, technical architecture, complete configuration reference, monitoring, deployment, and troubleshooting.

### Where to find what

| If you need… | See in the full doc |
| --- | --- |
| API endpoints and request/response shapes | `#api-endpoints` |
| Webhook triggers and scheduled runs | `#webhook-integration` |
| Service layout and dependencies | `#technical-architecture` |
| Every configuration variable | `#configuration-environment-variables` |
| Health checks and metrics | `#monitoring` |
| Production deployment steps | `#deployment` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- hunt open GitHub issues and rank them for fixability
- choose relevant files and code paths before patch generation
- generate, review, and refine a proposed fix through product-owned agents
- run validation inside configured safety limits
- open an attributed PatchHive pull request only when the result clears the gates
- enrich patch attempts with RepoMemory context when configured
- queue FailGuard candidates in RepoMemory when Smith rejects generated work

## Operating Model

| Role | Responsibility |
| --- | --- |
| Scout | Finds candidate issues and scores them for fixability. |
| Judge | Narrows the patch to the most relevant files and code paths. |
| Reaper | Generates the initial fix. |
| Smith | Reviews and improves the patch before it moves forward. |
| Gatekeeper | Runs validation and handles pull request delivery. |

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products repo-reaper --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5173`
Backend: `http://localhost:8000`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8000 npm run dev
```

## Configuration

| Variable | Purpose |
| --- | --- |
| `REPO_REAPER_GITHUB_TOKEN_RW` | Dedicated classic PAT used for RepoReaper writes. Use `public_repo` for public repositories or `repo` for private repositories; add `workflow` when workflow-file changes are allowed, or when GitHub refuses to update a fork because the original changed its workflows. |
| `BOT_GITHUB_USER` / `BOT_GITHUB_EMAIL` | Git identity for PatchHive commits and pull requests. Both are required: without them no run starts. |
| `PROVIDER_API_KEY` | Direct AI provider API key when not using a local OpenAI-compatible gateway. |
| `PATCHHIVE_AI_URL` | Optional OpenAI-compatible local gateway such as `@patchhive/ai-local`. |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | Shared bearer used by RepoReaper to call the local gateway; it is not a provider or OAuth token. Required with `PATCHHIVE_AI_URL`. |
| `OLLAMA_BASE_URL` | Optional Ollama endpoint. |
| `COST_BUDGET_USD` | Hard run budget ceiling; request payloads may only lower it. |
| `MIN_REVIEW_CONFIDENCE` | Minimum Smith confidence before validation and PR delivery. |
| `RETRY_COUNT` | Patch or validation retries for a fix that a webhook starts. Defaults to `3`. Other runs set their own. |
| `REAPER_MAX_ACTIVE_WORKERS` | Process-wide cap shared by manual, scheduled, and webhook patch/test workers. Defaults to `3` and is clamped to `1..=128`. |
| `REAPER_MAX_OPEN_PRS_PER_OWNER` | Open pull requests that one repository owner may have from RepoReaper, `1` to `100`. Defaults to `3`. With HiveCore set up, its limits apply instead. |
| `REAPER_ENABLE_UNTRUSTED_TESTS` | Enables validation commands for untrusted repos. Default is disabled. |
| `REAPER_TEST_SANDBOX` | Test sandbox mode, usually `docker`. |
| `REAPER_ALLOW_HOST_TESTS` | Allows host test execution when `REAPER_TEST_SANDBOX=host`. |
| `REAPER_TEST_TIMEOUT_SECONDS` | Validation timeout, defaulting to `600`. |
| `WEBHOOK_SECRET` | Optional webhook secret for watch-mode triggers. |
| `PATCHHIVE_REPO_MEMORY_URL` / `PATCHHIVE_REPO_MEMORY_API_KEY` | Optional RepoMemory context and FailGuard candidate destination. |
| `REAPER_API_KEY_HASH` | Pre-seeded app auth hash. Required with Docker, where the page cannot make the first key. From source, the page can make it instead. |
| `REAPER_SERVICE_TOKEN_HASH` | Optional service-token hash for HiveCore or other PatchHive service callers. |
| `REAPER_DB_PATH` | SQLite path for runs, costs, and PR tracking. |
| `REAPER_DB_POOL_SIZE` | SQLite connections. Defaults to `REAPER_MAX_ACTIVE_WORKERS` plus 4, or `PATCHHIVE_DB_POOL_SIZE` if that is larger. |
| `REAPER_WORK_DIR` | Local workspace used for cloned repositories and patch attempts. |
| `REAPER_PORT` | Backend port for split local runs. |

Generate `REAPER_ENCRYPTION_KEY` or the suite-wide `PATCHHIVE_ENCRYPTION_KEY` with `openssl rand -hex 32`. Startup checks reject short values and obvious placeholders; keep the chosen value stable because existing encrypted agent credentials cannot be recovered without it.

To reuse the same password across SignalHive, TrustGate, RepoReaper, and HiveCore, run `./scripts/set-suite-api-key.sh --stack first` from the monorepo root before starting the stack. For every PatchHive product, run `./scripts/set-suite-api-key.sh`. Once the hash is pre-seeded, RepoReaper can be used through a subdomain without remote bootstrap.

To give HiveCore a dedicated machine credential instead of reusing the operator login secret, generate a service token from `POST /auth/generate-service-token` and save that token in HiveCore Settings.

If you only want to work on public repositories, keep your GitHub token public-only. If you want RepoReaper to clone, push, and open pull requests against specific repositories, grant only the write permissions those repositories actually need.

AI and Platform Integrations: RepoReaper can run through direct provider APIs or through `@patchhive/ai-local`.

The local gateway can use the OS user's ChatGPT subscription through the
official Codex SDK. From the monorepo root, authenticate once with
`npm run auth:ai-local:codex`, run `npm run configure:ai-local`, and start the
gateway with `npm run start:ai-local`. The second command writes the gateway's
address and key into the root `.env`. RepoReaper never receives or stores
the Codex OAuth tokens. See
[ChatGPT Subscription AI](../../docs/chatgpt-subscription-ai.md).

A product `.env` of its own needs both lines:

```bash
PATCHHIVE_AI_URL=http://127.0.0.1:8787/v1
PATCHHIVE_AI_GATEWAY_API_KEY=<the same key as in the root .env>
```

Optional integrations:

- `PATCHHIVE_REPO_MEMORY_URL` to load remembered conventions, hotspots, and failure patterns, and to queue FailGuard candidates from Smith rejections
- `PATCHHIVE_TRUST_GATE_URL` to have TrustGate give the release review that every patch needs; without it RepoReaper reviews by itself

## Safety Boundary

- first-time API-key bootstrap is localhost-first
- untrusted repo test execution is disabled by default
- if tests are enabled, Docker sandboxing is the default; it needs a Docker client next to the backend, which the Compose container does not have, so tests are `skipped` there
- host test execution requires `REAPER_TEST_SANDBOX=host` and `REAPER_ALLOW_HOST_TESTS=true`, and for an untrusted repository also `REAPER_ENABLE_UNTRUSTED_TESTS=true`
- validation commands time out after `REAPER_TEST_TIMEOUT_SECONDS` seconds, defaulting to `600`
- validation uses the shared `disabled` / `skipped` / `failed` / `passed` vocabulary; only `passed` allows RepoReaper to open a non-draft pull request
- patch and test work shares the `REAPER_MAX_ACTIVE_WORKERS` process-wide capacity gate, including fixes that a webhook starts; approved maintainer follow-ups are outside it
- a webhook writes to GitHub only in watch mode, and only for a new issue labelled `bug`; a maintainer-feedback follow-up needs an exact operator approval instead, and does not depend on watch mode
- maintainer-feedback follow-ups add a commit to a pull request RepoReaper opened; they never open a competing pull request, only apply to pull requests RepoReaper tracks, and stop after three attempts on the same pull request
- follow-ups only go to draft pull requests; a commit that does not pass validation is still pushed, the pull request stays a draft, and RepoReaper's comment says the tests failed or the commit is unverified
- failed normal patch application tries `git apply --3way` before provider-backed self-healing
- validation and pull request publication are treated as explicit gates, not incidental side effects
- FailGuard is cross-cutting: RepoReaper can suggest candidates from Smith rejections, but RepoMemory owns review and promotion

RepoReaper is the only current PatchHive product that writes code and opens pull requests. It should be the last step in the early suite loop, after signal and trust layers have made the candidate work visible and reviewable.

## HiveCore Fit

HiveCore should treat RepoReaper as a product-owned autonomous action surface. It can show health, capabilities, run history, dispatchable actions, and PR outcomes, but RepoReaper keeps ownership of patch generation, validation, attribution, and pull request delivery.

Run dossiers include durable PatchHive contract v1 events. Read them from `GET /runs/:run_id/events`; `GET /runs/:run_id/artifacts` is a compatibility alias. Events persist run/attempt lifecycle, agent selection, patch generation, application, review, test, and pull-request publication outcomes.

## Standalone Repository

The PatchHive monorepo is the source of truth for RepoReaper development. The standalone [`patchhive/reporeaper`](https://github.com/patchhive/reporeaper) repository is an exported mirror of this directory.

Local notes:

- `frontend/` is RepoReaper's page.
- The Squad surface covers the complete preset lifecycle (save, activate/load, and delete), role editing, provider defaults, live model discovery/testing, model filters, encrypted credential posture, and cooldown clearing.
- Active teams and team presets persist in SQLite. Per-agent API keys and bot token overrides are encrypted at rest when `REAPER_ENCRYPTION_KEY` or `PATCHHIVE_ENCRYPTION_KEY` is set; without one of those keys, those secret fields stay memory-only and are not written to SQLite. Adding an encryption key later migrates existing plaintext active-team and preset secrets on boot.
- Dry Stalk is no-write, but it still needs at least a Scout agent because scoring and dry-run analysis use the AI agent pipeline.
