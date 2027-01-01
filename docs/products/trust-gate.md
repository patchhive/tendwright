# TrustGate

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="PatchHive logo" />
</p>

TrustGate reviews diffs before they move forward. It checks pasted unified diffs or GitHub pull request diffs against repo-specific safety rules, then returns a simple recommendation: `safe`, `warn`, or `block` — with the evidence behind it.

---

## Product Role

TrustGate is Tendwright's trust and safety layer: a product that checks AI-generated or pull-request-backed diffs against repo-specific risk rules. It does not rewrite code, approve code, merge pull requests, or turn every warning into hard policy. Its job is to make risk visible before downstream automation or maintainers advance a change.

FailGuard remains cross-cutting: TrustGate can suggest candidates, but RepoMemory owns the review and storage loop.

---

## Core Workflow

1. Accept a pasted unified diff (`POST /review`) or fetch a pull request diff directly from GitHub (`POST /review/github/pr`, `POST /webhooks/github`).
2. Normalize the diff and parse it into per-file patches with added/deleted line counts.
3. Resolve rules for the target repo — the saved rule set, or the defaults. Inline rules can only make them stricter.
4. Run each file through the rule engine:
   - **Blocked paths** — files that should not move forward without explicit intervention.
   - **Warn paths** — sensitive areas (auth, billing, infra) that deserve extra scrutiny.
   - **Blocked terms** — credentials, private keys, tokens.
   - **Suspicious terms** — `TODO`, `FIXME`, `eval(`, `rm -rf`, `unsafe`.
   - **Scope budgets** — max files, max additions, max deletions.
   - **Generated files** — lockfiles, dist/, build/, .pb.go, minified assets.
   - **Missing tests** — source code changes without accompanying test modifications.
   - **RepoMemory context** — testing expectations, hotspot history, failure patterns.
5. Score and classify: any blocking finding → `block`; any warning finding → `warn`; otherwise → `safe`.
6. Publish back to GitHub (when configured): a maintained PR comment plus a status signal—a commit status for PATs or a native check run for GitHub App authentication. Both go to the repository that the PR is in, also for a PR from a fork. If only one of the two arrives, the report's state is `report_partial` and `delivered` is `false`. TrustGate only edits a comment that its own account wrote.
7. Save the full review result to SQLite history.
8. Submit FailGuard candidates to RepoMemory for `warn` and `block` outcomes when RepoMemory is configured. A guardrail match or a RepoMemory that did not answer is not a new failure, so a review with no other finding submits nothing.

GitHub review and signed-webhook actions publish their decision evidence
automatically. TrustGate advertises those actions as automatic external writes;
it has no separate operator-approval-gated action.

---

## Inputs

| Input | Source |
|-------|--------|
| Unified diff text | `POST /review` body |
| GitHub pull request (owner/repo + PR number) | `POST /review/github/pr` body |
| Signed GitHub webhook (pull_request event) | `POST /webhooks/github` |
| Repo-specific safety rules | Saved in SQLite or inline in request |
| Report templates (check title, summary, text, comment) | Saved in SQLite per-repo or defaults |
| AI source label | `ai_source` field in request |
| RepoMemory context | Auto-fetched when `PATCHHIVE_REPO_MEMORY_URL` is configured |
| GitHub publishing preference | `publish_status` boolean in GitHub PR review request |

---

## Outputs

| Output | Details |
|--------|---------|
| Recommendation | `safe`, `warn`, or `block` |
| Risk score | 0–100 computed from finding severity, risky files, scope, generated files, and missing tests |
| Findings list | Keyed findings with label, severity (`block` / `warn`), detail, and evidence (path matches, line excerpts) |
| File assessments | Per-file status, additions/deletions, matched rules, generated flag, path policy note |
| Metrics summary | files_changed, additions, deletions, tests_changed, risky_files, blocked_findings, warning_findings, generated_files, source_files_changed |
| Saved review history | Full `ReviewResult` in SQLite; lightweight `ReviewHistoryItem` for list views |
| GitHub report outcome | Check run URL, commit status URL, comment URL, method (check_run / commit_status / pr_comment), rendered markdown |
| FailGuard candidate | Submitted to RepoMemory for `warn` and `block` outcomes when configured. The saved review keeps its id as `failguard_candidate_id`, and the page links to it |
| Template scope | Whether templates came from repo-specific saved config or defaults |

---

## Safety Boundary

TrustGate is **intentionally review-first**. It does not:

- Rewrite code or apply patches.
- Approve or merge pull requests.
- Turn every warning into hard policy.
- Hide product-specific decisions inside shared crates.

Its value is the clear risk call and the evidence trail.

---

## Local Development

### Docker Compose

```bash
cd products/trust-gate
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products trust-gate --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

| Mode | Frontend | Backend | Notes |
|------|----------|---------|-------|
| Docker Compose | `http://localhost:5175` | `http://localhost:8020` | External host ports |
| Split local dev | `http://localhost:5175` | `http://localhost:8020` | `npm run dev` + `cargo run` |
| Frontend preview | `http://localhost:4175` | `http://localhost:8020` | `npm run preview` + backend locally |
| Container internal | `http://frontend:8080` | `http://backend:8000` | Internal Docker ports |

Backend: `http://localhost:8020`
Frontend: `http://localhost:5175`

### Specialist UI

The TrustGate engine is mounted directly by `patchhive-backend` at
`/api/products/trust-gate`. Its frontend lives in
`frontend/`. Pasted-diff and live PR review, policy persistence, history and
detail evidence, diagnostics, PAT publishing, saved views, responsive layout,
and light/dark persistence are part of the product.

### Split Backend and Frontend

```bash
# Terminal 1
cd products/trust-gate/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/trust-gate/frontend
npm install
VITE_API_URL=http://127.0.0.1:8020 npm run dev
```

---

## Configuration

All configuration is via environment variables. The backend reads the `.env` in the repository's root, then the one in the folder it starts in. The root's values win. If `PATCHHIVE_ENV_FILE` names a file, the backend reads only that one.

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `PATCHHIVE_GITHUB_TOKEN_RO` | No | — | Shared classic PAT for PR diff reads. |
| `TRUST_GATE_GITHUB_TOKEN_RW` | No | — | Dedicated classic PAT for the commit status and the maintained comment. With it, webhook reviews publish without asking, and so do API reviews unless `publish_status` is `false`. Native check runs require a GitHub App. |
| `TRUST_GITHUB_WEBHOOK_SECRET` | No | — | Signed webhook secret for pull request events. Required to use `POST /webhooks/github`. |
| `TRUSTGATE_PUBLIC_URL` | No | — | Public URL for deep-links from GitHub artifacts back to saved TrustGate decisions (`/history/{id}`). |
| `PATCHHIVE_REPO_MEMORY_URL` | No | — | RepoMemory API base URL for context enrichment and FailGuard candidate submission. |
| `PATCHHIVE_REPO_MEMORY_SERVICE_TOKEN` | No | — | Preferred scoped RepoMemory machine credential in standalone-network mode. |
| `PATCHHIVE_REPO_MEMORY_API_KEY` | No | — | Compatibility RepoMemory operator API key. |
| `TRUST_API_KEY_HASH` | No | — | Pre-seeded SHA-256 hash, in hex, of the operator API key. Needed with Docker Compose ([#103](https://github.com/patchhive/tendwright/issues/103)). Without Docker you can generate the first key on the page or with `POST /auth/generate-key`. |
| `TRUST_SERVICE_TOKEN_HASH` | No | — | Service token record for HiveCore or other PatchHive service callers, written by `POST /auth/generate-service-token`. A plain SHA-256 hash, in hex, also works, but its token can only read runs, not start reviews ([#265](https://github.com/patchhive/tendwright/issues/265)). |
| `TRUST_DB_PATH` | No | `trust-gate.db` | SQLite database file path for rules, templates, and review history. |
| `TRUSTGATE_PORT` | No | `8020` | Backend listen port. |
| `TRUSTGATE_DB_POOL_SIZE` | No | `PATCHHIVE_DB_POOL_SIZE`, or `4` | SQLite connection pool size. |
| `RUST_LOG` | No | `info` | Rust / tracing log level. |

Tendwright-wide settings, such as `PATCHHIVE_BIND_ADDR`, `PATCHHIVE_CORS_ORIGINS` and
`PATCHHIVE_DB_PATH` (which wins over `TRUST_DB_PATH`), are in
[CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md). When HiveCore is connected, TrustGate
asks for its repository policy before each pull request review. Tendwright connects it by itself. A
TrustGate that runs alone needs `PATCHHIVE_HIVECORE_URL` and `PATCHHIVE_HIVECORE_SERVICE_TOKEN`.

### Auth bootstrap

To reuse the same API key across SignalHive, TrustGate, RepoReaper, and HiveCore, run:

```bash
./scripts/set-suite-api-key.sh --stack first
```

from the monorepo root before starting the stack. Once the hash is pre-seeded in `TRUST_API_KEY_HASH`, nobody has to create the first key from localhost.

The page in the product's own Docker setup always calls `http://127.0.0.1:8020`, so it works only in a browser on the same computer. To use TrustGate through a domain, run [Tendwright](../image-distribution.md), which serves the page and the API from one address.

To give HiveCore a dedicated machine credential instead of reusing the operator login secret, generate a service token from `POST /auth/generate-service-token` and save it in HiveCore Settings.

---

## Technical Architecture

### Backend Module Tree

```
backend/src/
├── lib.rs               ─ Router, auth handlers, health, overview, rules and templates
├── main.rs              ─ Starts the router on its own port
├── models.rs            ─ Request, template and history types; re-exports the engine's types
├── db.rs                ─ SQLite: rules, templates, reviews, health
├── github.rs            ─ GitHub reads and report publishing
├── startup.rs           ─ Configuration checks at startup
├── state.rs             ─ AppState (reqwest::Client with timeouts)
├── pipeline.rs          ─ Module hub
└── pipeline/
    ├── routes.rs        ─ Handlers for reviews, webhooks, history, runs, rule packs, capabilities
    ├── github.rs        ─ Pull request review: policy, fetch, review, publish, save
    ├── rules.rs         ─ Picks the saved or default rules for a repository
    └── types.rs         ─ Error type and AI source names

crates/patchhive-trust-gate-engine/src/
├── review.rs            ─ Applies the rules, scores, builds the ReviewResult
├── diff.rs              ─ Diff parser, path matching, generated and docs detection
├── rules.rs             ─ Rule packs, and how inline rules tighten saved ones
├── guard.rs             ─ Whether a change keeps the test that guards a lesson
├── failguard.rs         ─ Builds and submits FailGuard candidates
├── changes.rs           ─ Reviewed changes, for trying a lesson on them
├── store.rs             ─ Rules and reviews in SQLite
└── models.rs            ─ RepoRuleSet, ReviewResult, ReviewFinding and the rest
```

### Key Dependencies

| Dependency | Purpose |
|-----------|---------|
| `axum` 0.8 | HTTP framework (routing, middleware, extractors) |
| `tokio` | Async runtime |
| `rusqlite` (bundled) | SQLite database |
| `reqwest` (rustls-tls) | HTTP client for GitHub API and RepoMemory |
| `serde` / `serde_json` | Serialization |
| `uuid` | Review ID generation |
| `chrono` | Timestamps |
| `patchhive-trust-gate-engine` | The review engine: diff parser, path patterns (`*`, `?`, `[...]`), rules, scoring and FailGuard candidates. RepoReaper and MergeKeeper use it too. |
| `patchhive-product-core` | Shared PatchHive auth, rate-limit, startup, CORS, RepoMemory client, contract types |
| `patchhive-github-pr` | GitHub PR client (diff fetch, check runs, commit statuses, managed comments) |
| `tracing` / `tracing-subscriber` | Structured logging |

### Data Flow

```
┌───────────────────────────────────────────────────────────────────┐
│   Diff Acquisition                                                │
│   POST /review         POST /review/github/pr   POST /webhooks    │
│   (pasted diff text)   (owner/repo + PR number)  (GitHub event)   │
└─────────┬─────────────────────────┬──────────────────┬────────────┘
          │                         │                  │
          ▼                         ▼                  ▼
    ┌──────────────────────────────────────────────────────┐
    │  Diff Parser (parse_diff, engine: diff.rs)           │
    │  → Vec<FilePatch> with path, +/- counts, added lines │
    └───────────────────────┬──────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  Rule Resolution (rules.rs)                                  │
    │  Saved rules, or defaults. Inline rules only add to them.    │
    │  Neither → defaults.                                         │
    └───────────────────────┬──────────────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  RepoMemory Context (optional)                                │
    │  Fetch testing expectations, hotspots, failure patterns       │
    └───────────────────────┬──────────────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  Core Review Engine (engine: review.rs)                       │
    │  Per file:                                                    │
    │  • Blocked/Warn path matching                                 │
    │  • Blocked/Suspicious term scanning (added lines only)        │
    │  • Generated file detection                                   │
    │  • Docs-only path detection                                   │
    │  • Path policy annotations                                    │
    │  • Missing test detection (touches source without tests)      │
    │  • Scope budget checks (files, additions, deletions)          │
    │  • RepoMemory cross-referencing                               │
    │  → Findings, FileAssessments, recommendation, risk_score      │
    └───────────────────────┬──────────────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  GitHub Publishing (github.rs), pull requests only           │
    │  1. Check run (pref)                                         │
    │  2. Commit status                                            │
    │  3. PR comment                                               │
    └───────────────────────┬──────────────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  Persistence (db.rs)                                         │
    │  Save full ReviewResult to SQLite reviews table              │
    └───────────────────────┬──────────────────────────────────────┘
                            │
                            ▼
    ┌──────────────────────────────────────────────────────────────┐
    │  FailGuard Candidate (engine: failguard.rs)                  │
    │  Build lesson from findings + evidence                       │
    │  → Submit to RepoMemory                                      │
    └──────────────────────────────────────────────────────────────┘
```

### Default Rule Pack Starter Kits

Four built-in rule packs are available via `GET /rule-packs`:

| Pack | Scope Budget | Key Differences from Defaults |
|------|-------------|-------------------------------|
| **app** | 14 files, +550, -300 | Adds warn on routes/, db/, api/, config/; requires tests for ui/, components/ |
| **library** | 10 files, +320, -220 | Adds blocked on examples/, benchmarks/; requires tests for crates/, packages/ |
| **infra** | 8 files, +260, -160 | Blocks production/, modules/, environments/prod; warns on helm/, k8s/, deploy/ |
| **agent-patch** | 6 files, +220, -120 | Blocks prod/, release/, security/; warns on src/, app/, server/, backend/ |

### Default Rule Values

| Rule | Default |
|------|---------|
| Blocked paths | `.github/workflows/`, `infra/`, `terraform/`, `migrations/`, `schema.sql` |
| Warn paths | `auth/`, `permissions`, `billing`, `Dockerfile`, `docker-compose` |
| Require test for paths | `src/`, `app/`, `lib/`, `server/`, `backend/` |
| Test paths | `tests/`, `__tests__/`, `.test.`, `.spec.` |
| Suspicious terms | `TODO`, `FIXME`, `skip ci`, `eval(`, `exec(`, `unsafe`, `curl \| sh`, `rm -rf`, `password`, `secret`, `token` |
| Blocked terms | `BEGIN PRIVATE KEY`, `PRIVATE KEY-----`, `ghp_`, `github_pat_`, `sk-`, `AKIA` |
| Max files | 12 |
| Max additions | 400 |
| Max deletions | 250 |

---

## API Endpoints

All endpoints below are in `backend/src/lib.rs`. Protected endpoints require the `X-API-Key` header. A service token (`X-PatchHive-Service-Token`) works only for `GET /runs`, `GET /runs/:id` and the POST paths listed in `lib.rs`. Public endpoints are listed as such.

### Health & Status (all public)

| Method | Path | Description | Response |
|--------|------|-------------|----------|
| `GET` | `/health` | Service health | `{ status, version, product, review_count, rules_count, template_count, repo_count, auth_enabled, config_errors, db_ok, db_path, mode, github_ready, github: { token_configured, token_verified, webhook_secret_configured, public_url_configured, report_publish_configured } }` |
| `GET` | `/startup/checks` | Startup validation checks | `{ checks: [{ level, msg, code?, status? }] }` |
| `GET` | `/capabilities` | Advertised product capabilities (public) | `{ schema_version, product_slug, display_name, version, standalone, hivecore, routes, operating_modes, actions, links: [{ id, label, path }] }`. Each action has `id`, `label`, `method`, `path`, `description`, `starts_run`, `effect`, `approval` and more. See the [product API contract](../product-api-contract-v1.md). |

### Authentication (all public)

| Method | Path | Description | Response / Notes |
|--------|------|-------------|------------------|
| `GET` | `/auth/status` | Current auth status | `{ auth_configured, auth_enabled, service_auth_enabled, ... }` |
| `POST` | `/auth/login` | Verify API key | Body: `{ api_key }`. Returns `{ ok, auth_enabled, auth_configured }` or `503`/`401`. |
| `POST` | `/auth/generate-key` | Bootstrap first API key | Localhost-only. Fails with `403` if auth is already enabled. Returns `{ api_key, message }`. |
| `POST` | `/auth/generate-service-token` | Create a service token for machine-to-machine calls | Needs a valid `X-API-Key`, or a request from localhost while there is no API key. Fails with `403` if service auth is already enabled. Returns `{ service_token, message }`. |
| `POST` | `/auth/rotate-service-token` | Rotate existing service token | Needs a valid `X-API-Key`, or a request from localhost while there is no API key. Fails with `409` if there is no service token yet. Returns `{ service_token, message }`. |

### Review

| Method | Path | Auth | Description | Request Body | Response |
|--------|------|------|-------------|-------------|----------|
| `POST` | `/review` | Required (service dispatch) | Review a pasted unified diff | `{ repo (owner/repo), diff (unified diff text), ai_source (optional), rules (optional RepoRuleSet), dry_run (default: false) }` | `ReviewResult` — full review with findings, files, metrics. With `dry_run`, the review is not saved and RepoMemory is not told. RepoReaper uses it to check that a review is possible before it spends anything on AI. `400` on invalid repo/diff. |
| `POST` | `/review/github/pr` | Required (service dispatch) | Fetch and review a GitHub pull request diff | `{ repo, pr_number, ai_source (optional), rules (optional), publish_status (default: true) }` | `ReviewResult`. `400` on invalid repo/PR number. `403` if a repository policy or an opt-out blocks the repository. `502` if GitHub or HiveCore's policy can't be read. |
| `POST` | `/reviews/changes` | Required (service dispatch) | List the changes reviewed in a repository, one entry per pull request or pasted diff, with their files. Reads the newest 500 reviews | `{ repo, guard (optional) }` | `{ changes, older_left_out, unreadable }`. With a `guard`, each change has a `guard_state`. `400` on an invalid repo. |
| `POST` | `/webhooks/github` | Public (HMAC-verified) | Receive a signed GitHub pull_request webhook | Raw GitHub webhook payload | `{ triggered, event, action, recommendation, review }` on success. `403` if webhook secret not configured. `401` on signature mismatch. A `closed` or `reopened` event also tells RepoMemory how the pull request ended. For `closed`, `502` if RepoMemory is connected and did not record it. |

**Webhook actions supported:** `opened`, `reopened`, `synchronize`, `ready_for_review`. Other actions return `{ triggered: false }`.

### Rules & Templates

| Method | Path | Auth | Description | Request/Response |
|--------|------|------|-------------|------------------|
| `GET` | `/rules` | Required | List all saved rule sets | `{ rules: [SavedRuleSet] }` |
| `POST` | `/rules` | Required | Save or update a rule set for a repo | Body: `RepoRuleSet`. Returns `{ ok, repo }`. `400` on invalid repo name. |
| `DELETE` | `/rules/*repo` | Required | Delete rule set for a repo | Path: repo (owner/repo). Returns `{ ok }`. `400` on invalid name. |
| `GET` | `/templates` | Required | List report templates with defaults and variables | `{ templates: [SavedReportTemplateSet], defaults: ReportTemplateSet, variables: [{ key, description }] }` |
| `POST` | `/templates` | Required | Save or update report templates for a repo | Body: `ReportTemplateSet`. Returns `{ ok, repo }`. `400` if the check title, check summary or comment template is empty, or the repo is invalid. |
| `DELETE` | `/templates/*repo` | Required | Delete templates for a repo | Path: repo (owner/repo). Returns `{ ok }`. `400` on invalid name. |
| `GET` | `/rule-packs` | Required | List built-in starter rule packs | `{ packs: [RulePack] }` — see Default Rule Packs above. |

### History

| Method | Path | Auth | Description | Response |
|--------|------|------|-------------|----------|
| `GET` | `/overview` | Required | Counts for the page | `{ counts: { reviews, repos, safe, warn, block, rules, templates } }` |
| `GET` | `/history` | Required | List all reviews (newest first) | `{ reviews: [ReviewHistoryItem] }` |
| `GET` | `/history/:id` | Required | Get full review detail by UUID | Full `ReviewResult`. `404` if not found. |
| `GET` | `/runs` | Required | Recent review runs | Contract-based response from `ProductRunsResponse` |
| `GET` | `/runs/:id` | Required | Same as `/history/:id` (alias) | Full `ReviewResult`. `404` if not found. |
| `POST` | `/emergency-stop` | Required | The suite's emergency stop, sent by HiveCore. While it is on, nothing is written to GitHub | The order, and the running jobs, which cannot be cancelled. |

### Error Responses

`/auth/login` and the routes that save or delete rules and templates answer errors with the status code alone ([#269](https://github.com/patchhive/tendwright/issues/269)). Most other errors are JSON with an `error` text, sometimes with more fields such as `code`:

```json
{ "error": "TrustGate expects repos in owner/repo format." }
```

| HTTP Status | Typical Cause |
|-------------|---------------|
| `400` | Invalid repo name, empty diff, missing template fields, invalid PR number |
| `401` / `403` | Missing/invalid API key, webhook signature failure, webhook secret not configured, a repository that policy blocks |
| `404` | Review ID not found |
| `409` | No service token to rotate |
| `429` | Too many requests |
| `502` | GitHub API request failed (fetch PR, fetch diff), or HiveCore or RepoMemory did not answer |
| `503` | No API key or service token set up yet, or history can't be read |
| `500` | Database error, internal serialization failure |

---

## Monitoring

### Health Endpoint (`GET /health`)

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "TrustGate by PatchHive",
  "review_count": 42,
  "rules_count": 3,
  "template_count": 2,
  "repo_count": 5,
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "trust-gate.db",
  "mode": "review-first",
  "github_ready": true,
  "github": {
    "token_configured": true,
    "token_verified": true,
    "webhook_secret_configured": false,
    "public_url_configured": true,
    "report_publish_configured": true
  }
}
```

- `status`: `"ok"` if zero config errors and DB is healthy; `"degraded"` otherwise.
- `config_errors`: count of error-level startup checks.
- `db_ok`: whether the SQLite schema can be read.

### Startup Checks (`GET /startup/checks`)

Validates at boot: DB path, auth status, GitHub token, webhook secret, public URL, RepoMemory URL, public opt-out list. No check blocks startup.

### Logging

Configured via `RUST_LOG` environment variable (default: `info`). Uses `tracing` framework with env-filter.

---

## Deployment

### Docker Compose

Use [`products/trust-gate/docker-compose.yml`](../../products/trust-gate/docker-compose.yml). It builds
from the repository root, publishes the backend on port 8020 and the page on port 5175, reads the
`.env` beside it, and keeps the database in `./data`. [Local Development](#local-development) has the
steps for the first start.

### Resource Requirements

| Component | Minimum | Notes |
|-----------|---------|-------|
| Backend | 256 MB RAM, 1 CPU | Scales with diff size and rule complexity |
| Frontend | 256 MB RAM | Scales with concurrent users |
| Database | SQLite file | Size depends on review history volume |

### HiveCore Fit

HiveCore can surface TrustGate health, capabilities, run history, and contract support. TrustGate remains independently runnable and keeps its own rules, templates, decisions, and GitHub publishing behavior. RepoReaper has every patch reviewed by TrustGate before it publishes, and stops unless the answer is `safe`. Without TrustGate it uses the same engine built in.

---

## Troubleshooting

| Symptom | Likely Cause | Check / Fix |
|---------|-------------|-------------|
| `POST /review/github/pr` returns `502` | GitHub token missing or lacks permissions | Verify that `PATCHHIVE_GITHUB_TOKEN_RO` is a valid classic PAT with `public_repo`, or `repo` for private repositories |
| `POST /webhooks/github` returns `403` | Webhook secret not configured | Set `TRUST_GITHUB_WEBHOOK_SECRET` and match it in GitHub webhook settings |
| `POST /webhooks/github` returns `401` | HMAC signature mismatch | Verify the webhook secret in `.env` matches the one configured in GitHub |
| GitHub status or comment not appearing with a PAT | Missing write access or token not set | Give the PatchHive bot collaborator access and use a classic `public_repo` token for public repositories or `repo` for private repositories |
| Native GitHub check run not appearing | Publishing uses a PAT | PATs publish commit statuses; install and authenticate a GitHub App only if native check runs are required |
| `POST /auth/generate-key` returns error | Auth already bootstrapped or request not from localhost | Key generation is one-shot; use `TRUST_API_KEY_HASH` for pre-seeding |
| Reviews return "no findings" unexpectedly | Rules too permissive or diff is docs-only | Check saved rules for the repo via `GET /rules`; save stricter rules or add inline rules |
| RepoMemory context not appearing in reviews | `PATCHHIVE_REPO_MEMORY_URL` not set or unreachable | Check the URL and API key; if RepoMemory is configured but does not answer, the review goes on with a `repo_memory_unavailable` warning, so it is `warn` at best |
| `POST /review` returns `400` for valid diff | Missing or malformed `repo` field | TrustGate requires `owner/repo` format |
| DB errors at startup | SQLite path not writable or disk full | Check `TRUST_DB_PATH` directory permissions |
| High memory usage | Large diff with many files | Scope budget defaults limit to 12 files; unusually large diffs may increase memory |

### Debugging

- Enable debug logging: `RUST_LOG=debug`
- Check `/health` for `db_ok`, `config_errors`, and GitHub configuration status.
- Use `/startup/checks` for detailed boot configuration validation.
- Retrieve full review details via `GET /history/{id}`.
- Review raw SQLite data at `TRUST_DB_PATH` for audit/inspection.

---

## Report Template Variables

Available for use in `{{mustache}}`-style templates:

| Variable | Description |
|----------|-------------|
| `{{repo}}` | Reviewed repo in owner/repo format, in lowercase |
| `{{pr_number}}` | GitHub pull request number (when applicable) |
| `{{pr_title}}` | GitHub PR title (when available) |
| `{{base_ref}}` | Base branch name |
| `{{head_ref}}` | Head branch name |
| `{{ai_source}}` | Reported AI source (e.g. Codex, Copilot) |
| `{{source_kind}}` | Review source kind (`manual` or `github_pr`) |
| `{{emoji}}` | Recommendation emoji (🟢, 🟡, 🔴) |
| `{{recommendation}}` | Recommendation in lowercase |
| `{{recommendation_upper}}` | Recommendation in uppercase |
| `{{summary}}` | One-line TrustGate summary |
| `{{risk_score}}` | Computed risk score (0–100) |
| `{{files_changed}}` | Number of changed files |
| `{{additions}}` | Total additions in diff |
| `{{deletions}}` | Total deletions in diff |
| `{{tests_changed}}` | Number of touched test files |
| `{{generated_files}}` | Number of generated/lockfile files |
| `{{blocked_findings}}` | Count of blocking findings |
| `{{warning_findings}}` | Count of warning findings |
| `{{findings_markdown}}` | Markdown bullet list of findings |
| `{{findings_plaintext}}` | Plaintext findings list |
| `{{file_hotspots_markdown}}` | Markdown bullet list of risky files |
| `{{next_move}}` | Recommended next action |
| `{{details_markdown}}` | Markdown link back to TrustGate details |
| `{{details_url}}` | Direct TrustGate details URL |

---

## Related Products

| Product | Relationship |
|---------|-------------|
| **RepoMemory** | Repository-level knowledge base. TrustGate fetches context (testing expectations, hotspots, failure patterns) and submits FailGuard candidates for `warn`/`block` outcomes. |
| **HiveCore** | Suite orchestrator. Shows TrustGate's health, capabilities and run history, and can start reviews. |
| **SignalHive** | Signal analysis and alerting. Shares the same auth bootstrap flow. |
| **RepoReaper** | Autonomous remediation. Asks TrustGate to review each patch and publishes only one that is `safe`. |
| **MergeKeeper** | Merge readiness. Asks TrustGate to review the pull request, without publishing, and uses the verdict. |

---

## Standalone Repository

The PatchHive monorepo is the source of truth for TrustGate development. The standalone [`patchhive/trustgate`](https://github.com/patchhive/trustgate) repository is an exported mirror of this directory.

---

## Current Status

- **Version:** 0.1.0
- **Mode:** review-first
- **Database:** SQLite (per-instance, single-file)
- **Authentication:** API key (`tg-` prefix) and service token (`tg-svc-` prefix), stored as SHA-256 hashes
- **GitHub integration:** Token-based PR diff fetch, PAT commit statuses, GitHub App check runs, maintained PR comments, signed webhook ingestion
- **RepoMemory integration:** Context enrichment and FailGuard candidate submission
- **Typical use:** Review and make risk visible before AI-generated or PR-backed diffs advance
