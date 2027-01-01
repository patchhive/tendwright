# PatchHive Configuration Standards

This document records the **de facto configuration conventions** used across PatchHive
products. It is descriptive, not prescriptive: it captures what the products already do so
new products stay consistent and existing drift is visible.

The canonical monorepo source is the ignored root `.env`, seeded from [`.env.example`](../.env.example). Product `.env` paths may point to that file for standalone and Compose compatibility. The authoritative reference for any variable is the root example, the product's `.env.example`, and its
[detailed product doc](products/README.md). The README `## Configuration` table carries the
operator-facing essentials; the detailed doc carries the complete reference.

## Canonical Variable Suffixes

Every product prefixes its variables with its product slug and reuses a fixed set of suffixes:

| Suffix | Meaning | Example |
| --- | --- | --- |
| `_API_KEY_HASH` | SHA-256 hash, in hex, of the operator key. Generate the first key from the UI if unset. | `DEP_TRIAGE_API_KEY_HASH` |
| `_SERVICE_TOKEN_HASH` | SHA-256 hash, in hex, of a service token. A hash set by hand only lets its token read runs. Generate the token instead if HiveCore or another product must start work with it. | `DEP_TRIAGE_SERVICE_TOKEN_HASH` |
| `_PORT` | Backend listen port for split local runs. | `DEP_TRIAGE_PORT` |
| `_DB_PATH` | SQLite database path for runs / memory. | `DEP_TRIAGE_DB_PATH` |
| `_DB_POOL_SIZE` | SQLite connection pool size. | `DEP_TRIAGE_DB_POOL_SIZE` |
| `_PUBLIC_URL` | Public/base URL used for links back to saved runs (optional). | `MERGE_KEEPER_PUBLIC_URL` |
| `_GITHUB_WEBHOOK_SECRET` | HMAC secret for signed webhook verification (optional). | `TRUST_GITHUB_WEBHOOK_SECRET` |

To set a key yourself, hash it without a line break at its end:

```bash
printf '%s' "$KEY" | sha256sum
```

Keep only the 64 characters before the space. `scripts/set-suite-api-key.sh` does this for every
product at once. A bcrypt or Argon2 hash never matches, and while one is set the product also
refuses to generate a first key. Replace or remove the value and restart to get back in.

## Shared / Suite-Level Variables

These are not product-prefixed. They appear across multiple products:

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_ENV_FILE` | Optional explicit path to the canonical suite environment file. |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT used only by PatchHive GitHub read clients. Prefer `public_repo`; use `repo` only for intentional private-repository access. |
| `MERGE_KEEPER_GITHUB_TOKEN_RW` | MergeKeeper-only classic PAT for statuses and comments. A run asks for them, and a webhook run always does. |
| `REVIEW_BEE_GITHUB_TOKEN_RW` | ReviewBee-only classic PAT for its comment. A run asks for it, and a webhook run always does. |
| `TRUST_GATE_GITHUB_TOKEN_RW` | TrustGate-only classic PAT for statuses and comments. A run asks for them, and a webhook run always does. |
| `REPO_REAPER_GITHUB_TOKEN_RW` | RepoReaper-only classic PAT for branches, commits, and pull requests. |
| `PATCHHIVE_ENV_FILE_CREATE` | Set `true` to create an empty, owner-only `PATCHHIVE_ENV_FILE` when it is missing. Set by the images from `docker/bake.hcl`. |
| `PATCHHIVE_SETUP_CODE_IN_LOG` | Set `true` to log a setup code while a product has no key. Creating the first key with that code works from any address. Set by the same images. |
| `PATCHHIVE_TEST_GITHUB_API_URL` | Release tests only. Replaces GitHub's API address with a stand-in. Accepts only names that end in `.test`, and the unified backend refuses to start with any other value. |
| `PATCHHIVE_WEB_DIR` | Directory of built web pages for the unified backend to serve. Set by the same images. |
| `PATCHHIVE_OPT_OUT_LIST` | Set to `off` to stop reading the public opt-out list. Opt-outs already read still count. RepoReaper then writes only to repositories that its GitHub account administers. Read by every product. |
| `RUST_LOG` | Rust logging level. |
| `PATCHHIVE_PRODUCTS` | Products the unified backend runs: `all`, or names with commas between. |
| `PATCHHIVE_BIND_ADDR` | Address the server listens on. The unified backend needs an address and a port, and defaults to `127.0.0.1:8100`. |
| `PATCHHIVE_SUITE_API_KEY_HASH` | SHA-256 hash, in hex, of the unified backend's one operator key. |
| `PATCHHIVE_DB_PATH` | The unified backend's database file. Every product in it uses this one. |
| `PATCHHIVE_DB_POOL_SIZE` / `PATCHHIVE_DB_BUSY_TIMEOUT_MS` | SQLite connections per pool where a product sets no size of its own, and how long a query waits for a lock. |
| `PATCHHIVE_CORS_ORIGINS` | Browser origins that may call the APIs, with commas between. `*` allows every site. |
| `PATCHHIVE_RATE_LIMIT_MAX` / `PATCHHIVE_RATE_LIMIT_SENSITIVE_MAX` / `PATCHHIVE_RATE_LIMIT_WINDOW_SECS` | Requests allowed in a window, the lower limit for sensitive routes, and the window's length. Defaults: 300, 30 and 60 seconds. |
| `PATCHHIVE_TRUST_PROXY` | Set `true` only behind a proxy of your own. The server then believes the client address that the proxy forwards. |
| `PATCHHIVE_ALLOW_REMOTE_AGGREGATES` | Leave unset. Until a suite key exists, Tendwright's suite-wide data can be read only from the same machine. `true` removes that limit, so use it only behind a proxy that checks who is asking. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | Set `true` to allow API-key generation from non-localhost. Defaults to localhost-only. |
| `PATCHHIVE_<OTHER>_URL` / `PATCHHIVE_<OTHER>_SERVICE_TOKEN` / `PATCHHIVE_<OTHER>_API_KEY` | Standalone-network cross-product wiring. Prefer scoped service tokens; API keys are compatibility/operator alternatives. The unified backend supplies every enabled engine's mounted URL and process-local scoped credential directly—including HiveCore fleet polling and dispatch—without duplicating raw secrets into `.env` or HiveCore settings. |

## Per-Product Prefix Map

| Product | Prefix | Notes |
| --- | --- | --- |
| DepTriage | `DEP_TRIAGE_` | All but `_PUBLIC_URL` and `_GITHUB_WEBHOOK_SECRET`. |
| FlakeSting | `FLAKE_STING_` | All but `_PUBLIC_URL` and `_GITHUB_WEBHOOK_SECRET`. |
| RefactorScout | `REFACTOR_SCOUT_` | Adds `ALLOWED_ROOTS`, `ALLOW_REMOTE_FS`, `CLONE_TIMEOUT_SECS` (filesystem sandbox controls). |
| ReleaseSentry | `RELEASE_SENTRY_` | All but `_PUBLIC_URL` and `_GITHUB_WEBHOOK_SECRET`. |
| RepoMemory | `REPO_MEMORY_` | All but `_PUBLIC_URL` and `_GITHUB_WEBHOOK_SECRET`. |
| RepoReaper | `REAPER_` | Broadest set (AI provider keys, sandbox caps, encryption). |
| ReviewBee | `REVIEW_BEE_` | Full canonical set. |
| SignalHive | `SIGNAL_` | `SIGNAL_MARKER_REPO_LIMIT` is still in the example files, but nothing reads it. |
| TrustGate | `TRUST_` / `TRUSTGATE_` / `TRUST_GATE_` | **Mixed prefix — see deviations.** |
| VulnTriage | `VULN_TRIAGE_` | All but `_PUBLIC_URL` and `_GITHUB_WEBHOOK_SECRET`. |
| MergeKeeper | `MERGE_KEEPER_` | Adds `REQUIRE_APPROVAL`, `REQUIRE_CHECKS`, webhook secret, public URL. |
| HiveCore | `HIVE_CORE_` | Adds `HIVECORE_ENCRYPTION_KEY`, `PATCHHIVE_LAUNCHER_URL`, `PATCHHIVE_SUITE_BOOTSTRAP_SECRET`. |

## Known Deviations

These are real inconsistencies in the current codebase. They are documented here so they can
be reconciled deliberately rather than copied forward:

1. **TrustGate prefix split.** TrustGate uses `TRUST_API_KEY_HASH`, `TRUST_DB_PATH`,
   `TRUST_GITHUB_WEBHOOK_SECRET`, `TRUST_SERVICE_TOKEN_HASH` but `TRUSTGATE_PORT`,
   `TRUSTGATE_PUBLIC_URL`, `TRUSTGATE_DB_POOL_SIZE`, and `TRUST_GATE_GITHUB_TOKEN_RW`. New code
   should pick one; the others should then be aliased or migrated.
2. **HiveCore dual spelling.** `HIVE_CORE_API_KEY_HASH` / `HIVE_CORE_PORT` coexist with
   `HIVECORE_ENCRYPTION_KEY`. Prefer `HIVE_CORE_` for product-scoped vars.

## Rules for Adding a New Variable

1. Use the product slug prefix + a suffix from the canonical list above.
2. Add it to `.env.example` **and** the detailed doc's `## Configuration` section.
3. Document the scope/permission it implies (e.g. GitHub token scopes) in the same place.
4. Keep secrets as `*_HASH` or `*_SECRET` — never store raw tokens in the repo.
5. If the variable wires two standalone products together, use the
   `PATCHHIVE_<OTHER>_URL` / `_SERVICE_TOKEN` convention, with `_API_KEY` only as
   a compatibility alternative. Unified in-process wiring belongs in explicit
   runtime configuration and must still pass through normal scoped HTTP auth.

## Source of Truth

- Per-variable intent and defaults: `products/<slug>/.env.example`
- Complete reference + scope notes: `docs/products/<slug>.md` → `## Configuration`
- GitHub token scope guidance: [github-token-scopes.md](github-token-scopes.md)
