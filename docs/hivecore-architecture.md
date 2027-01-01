# HiveCore Architecture

**Status: partial.** The conductor and the governance kernel run. Section 3 marks each part.
Written 2026-07-25, last checked against the code 2026-12-31.

Each section says where it stands:

- **Built:** it's in the code on `main`.
- **Partial:** some of it is, and the section says what isn't.
- **Proposed:** a design. Nothing does it yet.

This is the canonical design for HiveCore. It replaces the HiveCore direction previously spread
across [suite-backend-direction.md](suite-backend-direction.md),
[hivecore-repository-safety-and-pr-budgets.md](hivecore-repository-safety-and-pr-budgets.md),
and the `## HiveCore Notes` section of [AGENTS.md](../AGENTS.md). Those documents remain accurate
about the *policies* HiveCore owns; this document is about what HiveCore **is**, what it must
become to run the suite, and what today's implementation actually does.

The premise that drives everything below:

> **HiveCore should be able to run the whole suite.**

Not "orchestrate on request." Operate it. The operator declares intent; HiveCore keeps the suite
satisfying that intent — discovering work, dispatching product actions, enforcing policy, staying
inside budgets, and stopping when something is wrong. The twelve products are its capabilities.

---

## 1. HiveCore is four layers, not one product

| Layer | Question it answers | Where it should live |
| --- | --- | --- |
| **Fleet** | Is it running, healthy, paired, proven? | supervisor task in `patchhive-backend` |
| **Kernel** | May this happen? | typed modules in `patchhive-product-core`, in-process |
| **Conductor** | What should happen next, right now? | supervisor loop in `patchhive-backend` |
| **Cockpit** | What is happening, and how do I intervene? | frontend, no backend of its own |

The kernel is *authority*: repository policy, PR budgets, approvals, credentials, registry, audit.
Every write-capable product depends on it. The cockpit is a *view*. HiveCore now runs inside
`patchhive-backend` with the other products, but RepoReaper still asks it over HTTP, with
fail-closed semantics, a question that could be answered inside the SQLite transaction it is
already in.

The kernel matters more than its place in the
[migration order](suite-backend-direction.md#no-proxy-product-migration-ladder) suggests, where
HiveCore came after the eleven specialists. It is the least product-specific code in the suite
and the hard dependency of the only product that opens PRs.

---

## 2. Current implementation: what HiveCore actually does today

**Status: built.** Read in full on 2026-07-25, with later changes noted under each blocker.

### What is genuinely built

- **Fleet lifecycle supervision,** only where each product is a service of its own. Tendwright
  refuses it, because it runs them all in one process: see [section 5](#5-the-launcher-under-the-unified-backend).
  `pipeline/setup.rs` drives `patchhive-launcher`:
  preflight gating on `start_ready` / `start_blockers`, image pull-vs-build phase detection,
  background fleet-launch jobs with a per-product step machine
  (`queued → build|pull|start → health → pair → ready|attention|failed`), health-wait loops,
  credential-requirement discovery, `.env` writes through the launcher, per-product
  start/stop/restart/logs.
- **Credential brokering in embryo.** `pipeline/provision.rs` mints and rotates downstream product
  service tokens (`/auth/generate-service-token`, `/auth/rotate-service-token`), authenticating
  with a one-time operator key or `PATCHHIVE_SUITE_BOOTSTRAP_SECRET`. Tokens are stored
  server-side, encrypted at rest when `HIVECORE_ENCRYPTION_KEY` is set, and never exposed to the
  browser. `stored_service_token_cannot_read_runs` detects a stale token by observing 401/403 on
  `/runs` and re-pairs automatically.
- **Tiered smoke proof.** `pipeline/smoke.rs` runs the manifest-declared `first-stack`,
  `read-only-fleet`, `write-dry-run`, and `release-gate` tiers, with per-step evidence persisted to
  `first_stack_smoke_runs`. Product manifests own action fixtures, timeouts, and accepted startup
  check identities.
- **Atomic PR budgets.** `db::reserve_pr_slot_with_connection` performs expiry, both budget-layer
  checks, insert, and audit inside one `TransactionBehavior::Immediate` transaction. The
  `min(product remaining, suite remaining)` rule holds and is unit-tested. Publication advances
  the short reservation to a durable `publishing` lease before GitHub is mutated; uncertain final
  acknowledgements retain capacity while RepoReaper retries the exact PR URL from durable state.
- **Contract drift reporting.** Per-product `/health`, `/startup/checks`, `/capabilities`,
  `/runs`, `/runs/{id}` checks, with `locked` / `skipped` states excluded from the drift count.
- **Explicit dispatch persistence.** A completed remote request becomes
  `persistence_uncertain`, never `dispatched`, if the action event or approval
  consumption cannot be stored. The response retains remote evidence, blocks
  replay, and action-history read failures remain explicit unavailable evidence.

### The blockers

**B1 — Closed: product identity has one canonical registry.**
`services/patchhive-backend/registry/products/*.toml` owns product identity, presentation order,
display metadata, standalone URLs, safety posture, capabilities, routes, health contracts, and
migration stage. HiveCore parses those same embedded manifests at startup; an invalid, incomplete,
duplicate, or mismatched record fails startup instead of producing an empty or partially trusted
catalog. The former `PRODUCT_CATALOG` and injected safety-only map are gone.

**B2 — Closed: suite observations are durably materialized.**
A bounded background poller captures all product runtime and run evidence into current snapshot
tables and records every refresh in a typed snapshot-cycle ledger. Cycles are `running`,
`succeeded`, `failed`, or `unknown`; a process restart converts an interrupted `running` record to
`unknown`, and contradictory stored evidence decodes the same way. Normal overview, product, Ask,
v3 runtime, and v3 run-index reads use those tables instead of probing the fleet at request time.

Health, startup checks, capabilities, and run history retain tagged `observed`, `failed`,
`not_observed`, or `not_applicable` evidence in storage. A missing first snapshot is
`not_observed`, a storage failure is `failed`, and neither becomes `offline`, zero runs, zero
latency, or 100% uptime. Operational setup and smoke actions may still perform explicit live
checks because their purpose is to test or change current state.

**B3 — Closed: approval authority is a durable object.**
`pipeline/dispatch.rs` still blocks destructive actions. Approval-gated and PR-opening actions
instead create a durable pending record for the exact normalized dispatch. The operator grants
that fingerprint once; HiveCore atomically changes it to `consuming` immediately before the
remote request and records a terminal `consumed` outcome even when the product rejects the call
or the transport result is uncertain. A changed action contract, payload, origin, repository,
run, scope, or effect cannot reuse the grant.

**B4 — Closed: public opt-out authority and ingestion are implemented.**
The Registry accepts assertions and revocations only after GitHub verifies repository-owner or
administrator authority, retains both lifecycle states and their audit events, and publishes a
public list. Every product except RepoMemory reads that list into the shared repository-policy
store. The saved state is `off`, `read`, or `failed`, with the age of the list; an unavailable or
malformed list never becomes permission or a reassuring success, and RepoReaper writes nothing to
GitHub without a list from the last 24 hours.

**B5 — Closed: PR lifecycle reconciliation is proactive and durable.**
Reserved slots have a short lease and committed slots have a bounded long lease (30 days by
default). HiveCore now polls every committed PR through the suite read credential, preserves open
capacity, and releases only the exact reservation whose GitHub PR is positively observed closed or
merged. Missing credentials, partial GitHub failures, malformed URLs, interrupted sweeps, and
contradictory stored lifecycle evidence remain explicit states and never free capacity.

**B6 — Closed: fleet-launch state is durable and typed.**
Fleet plans and every product step are stored in SQLite before host control advances. One
transactional claim prevents concurrent launches; a renewed lease bounds abandoned work. Job and
step lifecycles distinguish queued, running phases, successful/no-op/attention/failure terminals,
blocked work, and unknown evidence. Restarted, expired, malformed, or contradictory active state
becomes `unknown` and releases its claim instead of disappearing or pretending to finish. The v3
bootstrap panel reads, polls, and controls this durable state.

**B7 — Closed: smoke policy is canonical, typed product metadata.**
Every product manifest now declares its smoke-tier membership, optional action, payload fixture,
and timeout. HiveCore derives its product sets and dispatch behavior from that registry instead of
carrying per-slug literals. Startup warnings used by smoke gates carry stable `(code, status)`
identities, and a product manifest explicitly lists the identities acceptable for local operation.
Unidentified, unlisted, failed, or newly introduced warnings remain visible and cannot become an
accepted autonomy signal merely because their prose resembles an old message.

**B8 — Closed: bootstrap authority is durable, encrypted, and explicit.**
HiveCore accepts a validated externally managed `PATCHHIVE_SUITE_BOOTSTRAP_SECRET`, or generates a
machine-random authority only when a valid stable `HIVECORE_ENCRYPTION_KEY` is available. Generated
authority is encrypted before a singleton SQLite insert and is reloaded after restarts; it is never
placed into the live process environment. The launcher accepts authority from HiveCore and writes
it only to the hardened downstream product environments that must validate pairing; it does not
generate authority or write it back into HiveCore configuration. The setup contract and v3 wizard preserve `ready`,
`not_configured`, `invalid`, and `unknown` states, including whether ready authority comes from the
environment or encrypted persistence. Missing keys, wrong keys, plaintext rows, malformed secrets,
and database failures cannot become permission to pair products.

---

## 3. Target design

### 3.1 One authority trait, three implementations

**Status: proposed.** RepoReaper talks to HiveCore through the HTTP client in
`patchhive_product_core::hivecore_policy`, in Tendwright too.

Products would never know whether the authority is local or remote:

```rust
#[async_trait]
pub trait SuiteAuthority: Send + Sync {
    async fn evaluate(&self, req: OperationRequest) -> Result<Decision>;
    async fn reserve_pr(&self, req: ReservationRequest) -> Result<Reservation>;
    async fn commit_pr(&self, id: ReservationId, url: &str) -> Result<()>;
    async fn release_pr(&self, id: ReservationId, reason: ReleaseReason) -> Result<()>;
    async fn request_approval(&self, req: ApprovalRequest) -> Result<ApprovalState>;
}
```

- `InProcessAuthority` — same pool, real transactions, atomic reserve without a network hop.
- `RemoteAuthority` — today's HTTP client, for standalone deployments; fails closed as documented.
- `StandaloneAuthority` — **explicit and named.** Today "no HiveCore URL configured" is a silent
  config absence that yields standalone behavior. It becomes a declared mode that appears in
  startup checks and stamps `source: standalone` on every decision recorded in run evidence.

### 3.2 Policy is one pure function

**Status: partial.** `repo_policy::evaluate` decides opt-out, denylist, allowlist and trust, and
keeps the whole chain of reasons. It reads the lists from the database itself, and the owner,
product and suite limits are checked separately, where a slot is reserved.

Fetch all inputs, then decide:

```rust
pub fn evaluate(inputs: &PolicyInputs, req: &OperationRequest) -> Decision
```

Fixed precedence, exactly the documented order: public opt-out → operator denylist →
allowlist/scope → operation trust requirement → product safety and approval → per-owner open-PR
and cooldown policy → per-product PR capacity → suite ceiling → atomic reservation. A pure function makes the whole matrix
table-driven-testable, which is the only basis on which to trust a safety kernel.

Every `Decision` carries the full reason chain, not a verdict.
`denied by suite ceiling (10/10); product had 3 remaining` is product evidence; a 403 is not.

Products request a **named operation**, never general permission: `open_pull_request`,
`execute_repository_tests`, `publish_maintained_comment`, `clone_repository`, `dispatch_product`.
A new risky operation is a new enum variant, forcing the safety conversation at compile time.

Allow, deny and opt-out entries are structured rows now, not free text in `suite_settings`.

### 3.3 One append-only ledger; everything else is a projection

**Status: partial.** HiveCore has an append-only `hive_core_suite_events`, but not the other
tables below. PR budgets, approvals, work items and maintainer messages still keep event tables
of their own.

```text
suite_events        append-only: id, ts, actor, product, repo, run_id, operation,
                    kind, decision, reason_chain (json), policy_version
suite_policy        desired state: opt-outs, denylist, allowlist, trust grants
suite_budgets       ceiling + per-product maxima
pr_reservations     live leases only — the one mutable, transactional table
```

Budget usage, audit trail, and drift history become reads over `suite_events`. A control plane
whose audit log is written *alongside* its state changes eventually disagrees with them.
`product_action_events` and `pr_budget_events` are two such parallel logs of different things.

`pr_reservations` stays mutable because leases need expiry and atomic claim — reuse the
`patchhive_product_schedules::claim_due` idiom rather than inventing a second concurrency pattern.

### 3.4 Materialized suite state replaces live fan-out

**Status: built,** under other table names: see **B2**.

A background poller writes, on its own cadence:

```text
product_state           slug, status, health json, startup counts, observed_at, stale
product_capabilities    slug, actions json, links json, hivecore support, observed_at
product_runs_index      slug, run_id, status, title, summary, created_at, observed_at
```

Every HTTP read is a table read. `/overview` no longer fans out. Staleness is explicit data,
not an implicit consequence of a timeout. This is a large win independent of autonomy — it removes
repeated live HTTP fan-out from frontend polling — and it creates the history the conductor needs.

### 3.5 Approvals as objects

**Status: built.**

An approval is a record whose subject is a **specific proposed dispatch**: product + action +
repository + run + normalized input hash + origin + effect + required scopes. Its tagged lifecycle
is `pending | granted | denied | revoked | consuming | consumed | expired | unknown`. Grants are
**scoped and single-use** — an approval for run `X` cannot authorize run `Y`, and `consuming`
prevents replay if HiveCore loses the remote result. Mutating schedules and pipeline stages create
pending approvals instead of executing. The v3 approval inbox owns grant, deny, revoke, and
dispatch controls plus the audit history. When a suite-run approval is consumed, HiveCore
reconciles that exact step with the resulting action event. Steps skipped after the original halt
remain skipped; approval does not silently resume a partially executed composition.

### 3.6 The operator's unit of input is intent, not runs

**Status: partial.** Mandates are built. The operator makes them on the Mandates page or through the API,
not in TOML, and a mandate's `pr_budget` isn't checked when a pull request is opened
([#121](https://github.com/patchhive/tendwright/issues/121)).

```toml
[mandate.rust-cli-maintenance]
objective    = "reduce maintenance pressure in Rust CLI tooling"
scope        = { topics = ["cli", "rust"], languages = ["rust"], min_stars = 50 }
allowlist    = "saved:vetted-orgs"
autonomy     = "act_with_approval"   # observe | propose | act_with_approval | act
pr_budget    = 3                      # under the suite ceiling, never over
cost_budget  = { usd_per_day = 5.0, usd_per_run = 1.0 }
politeness   = { per_owner_open_prs = 1, cooldown_after_close = "14d" }
```

Runs are the *output* of a mandate. This is the difference between a suite that can be
orchestrated and a suite that runs itself.

**Built as of 2026-08-02:** mandates live canonically in HiveCore SQLite and are managed through
the operator API and the Mandates page. Their lifecycle is `active | paused | archived | unknown`; edits use
an optimistic revision, and malformed stored lifecycle evidence is never treated as active.
The requested autonomy is kept exactly. What a mandate may really do is the lower of that and
what the smoke tiers have proven, up to `act`: see [3.13](#313-autonomy-is-a-ladder-gated-by-the-smoke-tiers).

### 3.7 The Conductor: a reconciliation loop, not a workflow engine

**Status: built.**

Single-writer, tick-based, fully restartable, no in-memory state that matters:

```text
observe   → materialized product state, open PatchHive PRs, budget usage, in-flight
            runs, work backlog, GitHub rate-limit headroom, cost spend
plan      → per active mandate: smallest next action that advances it and is admissible
admit     → kernel evaluate() + resource leases; drop or defer what fails
dispatch  → product action via advertised capability, as a normal run
settle    → ingest results, update work ledger, feed outcomes back
```

Each tick is bounded, idempotent, and written to the ledger. Dispatch is keyed on a work item's
lease, not on loop position, so a crash mid-tick recomputes cleanly. If HiveCore ever runs
multi-process, add a leader lease; the loop logic is unchanged.

**Executable loop:** HiveCore runs the loop every five minutes and on an
operator request. A durable SQLite lease makes it single-writer across processes; an expired lease
turns the abandoned running tick into an explicit failure before another tick claims leadership.
Each tick considers at most 10 active mandates by default (configurable up to 25), records the exact
SignalHive discovery payload, dispatches admitted discovery, ingests concrete findings, and invokes
the leased work worker. `observe` mandates produce an `observed_only` decision; higher requested
authority is bounded by durable smoke proof and the reputation governor.

### 3.8 Work ledger, with dedup as a safety property

**Status: built,** apart from one state. The ledger's states are `discovered`, `dispatching`,
`awaiting_approval`, `dispatched`, `shipped`, `completed`, `blocked`, `failed`, `abandoned` and
`unknown`. `gated` exists too, but nothing sets it
([#267](https://github.com/patchhive/tendwright/issues/267)). The sketch below is the original one.

```text
work_items
  id, mandate_id, kind, repository, subject_ref
  fingerprint      -- stable hash of (kind, repo, subject identity)
  state            -- discovered|triaged|gated|ready|dispatched|shipped|abandoned
  attempts, next_attempt_at, lease_until
  origin_run_id, current_run_id
  outcome, outcome_reason
```

The `fingerprint` unique constraint stops twelve products discovering nightly from re-processing
the same issue forever, and stops PatchHive from re-opening a PR on something a maintainer already
closed. That second case is reputation, so dedup is treated as safety-critical, not as an
optimization. Repository work belongs here; broad fleet launches use the separate durable leased
job substrate from B6 because they have no repository or subject identity to fingerprint.

HiveCore persists normalized work proposals behind
`POST /work-items/proposals`, exposes list/detail reads, and records rediscovery without replacing
the first plan. The stable fingerprint contains only kind, normalized GitHub repository, and
subject reference, so a different discovering product still converges on the same row. New rows
begin `discovered`; the worker atomically claims them as `dispatching`, then records approval,
dispatch, shipment, completion, blocking, or failure. Expired claims recover without treating
uncertain work as complete, and malformed stored states decode as `unknown`. Fleet launches use a
separate durable leased job substrate because a broad launch is not repository work.

Broad discovery intent is intentionally recorded in conductor-tick history rather than forced into
`work_items`: before discovery there is no truthful repository or subject identity to fingerprint.
Only concrete findings enter the work ledger. This keeps a planned search distinguishable from a
piece of repository work and prevents fake sentinel repositories from becoming dedup identities.

Authenticated products may submit up to 100
structured findings atomically through `POST /work-items/findings`. Each finding carries a stable
product/run/finding source, normalized work identity, proposed dispatch, optional existing mandate,
rationale, and structured evidence. Exact retries return the original receipt without another
event. Reusing a source with changed evidence or intent is a conflict. Independent sources that
identify the same work fingerprint deduplicate to one work item while every source receipt remains
queryable. Ingestion does not itself grant permission: smoke, pause, resource, product capability,
approval, and release-gate checks still apply before the proposal can advance.

### 3.9 Backpressure: shape the funnel by what can actually ship

**Status: built.**

The scarce resource at the bottom is outbound PR slots. If the ceiling is 10 and 10 are open,
discovery **throttles** rather than piling findings into a queue that cannot drain — otherwise the
suite burns GitHub rate limit and AI spend generating patches that will never ship.

The conductor pulls, never pushes, sized to
`min(product remaining, suite remaining, cost headroom, sandbox slots)`. Governed resources:

- **GitHub API rate limit** — the conductor observes the shared read identity's live GitHub core
  rate evidence and preserves a configured remaining-request floor before admitting discovery.
- **AI spend** — per-mandate and suite-wide daily caps, checked before dispatch.
- **Sandbox and clone slots** — bounded concurrent test execution, the highest-risk resource.
- **Per-owner politeness** — one open PR per owner, cooldown after close-without-merge.

Each proposal tick reads active reserved/committed PR
usage after expiring stale leases, then derives exact suite and RepoReaper headroom. For each
non-observe mandate it subtracts concrete discovered backlog from the mandate PR limit, fairly
allocates the shared remaining headroom across the current bounded slice, and narrows SignalHive's
`max_repos` to that admitted amount. No capacity produces a typed `capacity_deferred` decision with
all limiting layers. Invalid stored limits fail the tick. Live GitHub-rate evidence gates discovery;
atomic AI-spend reservations, sandbox leases, per-mandate spend limits, and per-owner PR/cooldown
evidence gate concrete work. The final PR reservation repeats the per-owner check inside its
immediate transaction, resolving canonical mandate limits or conservative direct-run defaults, so
standalone and concurrent run paths cannot bypass politeness. Missing or contradictory evidence
fails closed.

### 3.10 Outcome feedback

**Status: built.**

Every reconciled PR resolves to merged or closed-unmerged and is written to the unified outcome
ledger. Those outcomes drive per-owner cooldown and a **global slowdown** when the rolling
closed-unmerged rate crosses the configured invariant. Slowdown caps effective authority at
`propose`; closed-unmerged work is submitted to RepoMemory as a FailGuard candidate when configured.

The GitHub reconciliation sweep that fixes **B5** produces exactly this signal, so the leak fix and
the feedback loop are the same piece of work.

### 3.11 Declarative pipelines over the existing run contract

**Status: built,** in `pipeline/suite_runs.rs`.

No bespoke workflow engine. A suite run is **a run whose steps are runs**:

```toml
[[stage]]
product = "signal-hive"
action  = "scan"
[[stage]]
product = "repo-reaper"
action  = "dry_run"
targets = { from_step = 1, path = "repos", field = "full_name", assign_to = "target_repo", max_targets = 5 }
gate    = "exists($stages.1.repos)"
```

Stages resolve inputs from prior stage artifacts, each stage produces a normal product run
inspectable in normal history, and the kernel evaluates the gate. **Orchestration cannot widen a
safety boundary** — a stage dispatch passes through `evaluate()` identically to an operator click.
HiveCore composes; it never elevates.

It has ordered steps, per-step payloads, explicit target references,
declarative TOML submission, and bounded result gates. Gates accept only `exists(path)` and simple
comparisons against JSON/string literals; there is no arbitrary evaluator, and unresolved or
malformed evidence fails the stage closed. The Suite runs page exposes both the composer
and TOML submission.

Target references are explicit, never inferred. A step declares `targets = { from_step, path,
field, assign_to, max_targets }`; HiveCore resolves that path in the referenced step's response
body and dispatches once per resolved target with `assign_to` set. Inference — "a scan produced
repositories, so the next step probably wants them" — is a guess about operator intent applied
to actions that reach real repositories, and it is not made.

Settled properties, each pinned by a test:

- **Forward and self references are rejected before the first dispatch.** A composition mistake
  reported halfway through a run has already touched repositories.
- **Zero resolved targets fails the step.** A fan-out that dispatched nothing and reported
  success is how a run that did no work gets read as a run that found nothing wrong.
- **A wrong path is an error, not an empty list.** The two are indistinguishable at the call
  site and only one is the operator's fault.
- **Only a successful response supplies targets.** A later step must never fan out over whatever
  an error body happened to contain.
- **Caps are the server's.** `max_targets` from a client is clamped to 25 per step, with 100
  dispatches per run — fan-out multiplies, and five steps at twenty-five each is a hundred and
  twenty-five dispatches from a form that looked like five.
- **Duplicate targets collapse.** One repository surfacing twice is one piece of work.
- **A run where everything was skipped is not `completed`.** Zero failures is not success when
  nothing ran.
- Each expansion is a separate recorded step carrying its own payload and target, so evidence
  stays per-target rather than per-composition.

### 3.12 Fleet supervision fails closed, including on absence

**Status: partial.** RepoReaper publishes nothing without a safe review and, where HiveCore is
configured, its answer. Work that needs RepoMemory's context goes on without it. There is no
`blocked_on` state, and no product is quarantined after failed restarts.

The rule, hardcoded:

> If a product that gates an action is unavailable, the gated action stops. It does not proceed
> ungated, and it does not silently reroute.

TrustGate down means diffs needing review stop. RepoMemory down means work needing context defers.
Kernel unreachable means all mutating work halts. Each is a visible
`blocked_on: trust-gate unavailable` state on the work item, not an absence in a log.

Restart is backoff-governed and bounded: three failed restarts move the product to `quarantined`
and dependent mandates to `blocked`, loudly. A system that restarts a crashing product forever
hides a bug until it becomes an incident.

### 3.13 Autonomy is a ladder gated by the smoke tiers

**Status: built.** A mandate may observe until the read-only tiers pass. It may then propose,
act with approval once `write-dry-run` passes, and act once `release-gate` passes.

The tiers (`first-stack` → `read-only-fleet` → `write-dry-run` → `release-gate`) are
autonomy gates: a mandate cannot be raised to `act` until the corresponding tier passes for the
products it uses, and a tier regression automatically demotes it. This turns a manual validation
ritual into an enforced invariant using the typed smoke-policy machinery completed in **B7**.
The conductor computes earned authority from durable tier evidence on every tick and work claim.
It automatically demotes a request when proof is missing or regresses; it never raises authority
beyond the mandate request. A rolling outcome slowdown can independently cap writes at `propose`.

Durable suite-wide, per-mandate, per-product, and per-repository pause authority takes effect before
new dispatch. Existing work drains without being abandoned, and the pause record exposes that drain
state. Unknown pause evidence blocks new work.

The emergency stop is a separate authority for the whole suite: it also cancels running work where a
product can, and blocks every write to GitHub. See [HiveCore](products/hive-core.md#emergency-stop).

### 3.14 Conformance is a product feature

**Status: partial.** A runbook compares what a product offers with its manifest. There is no
scorecard with a version, and no check of what a product really did.

Promote drift reporting into a conformance suite the kernel runs against every registered product:
does `/health` match the manifest, do declared routes exist, does declared safety posture match
observed behavior. A product declaring `read_only` that emits a write event is a **conformance
failure**, loudly. Output is a per-product scorecard with a version stamp. This is what makes
"reveal where products drift and help standardize them" real rather than aspirational, and it is
cheap once **B1** is fixed because the manifests already declare enough.

### 3.15 Credentials: broker, never proxy

**Status: proposed.** Each product still resolves its own GitHub tokens.

The kernel would own tokens; the cockpit gets status and rotation workflows, never material. Products
request a scoped handle for a named operation, and the broker centrally enforces the invariant that
**write operations resolve only `<PRODUCT>_GITHUB_TOKEN_RW`, and a missing write token is never
satisfied by the read token.** That rule currently lives in each product's discipline. One broker
makes it structurally impossible to violate, and every issuance lands in `suite_events`. This is a
generalization of what `provision.rs` already does for service tokens.

---

## 4. What HiveCore must refuse to be

- Not a second product database — no direct product-table reads; everything through advertised APIs.
- Not a home for product-specific scoring or heuristics.
- Not a proxy that smooths over drift — gateway mode is a bridge, and hiding differences is the
  failure mode.
- Not UI-authoritative — a browser counter is informative; the backend reservation is the authority.
- Not bypassable by running a product standalone without noticing.

---

## 5. The launcher under the unified backend

`patchhive-launcher` exists because each product is its own Docker service with its own compose
file, `.env`, ports, and image. Its API is per-product lifecycle:
`/products/:slug/{start,stop,restart,logs}`, `/stacks/first/{start,stop}`,
`/stacks/all/{start,start-ready}`, `/setup/{requirements,env/:slug}`.

Under `PATCHHIVE_PRODUCTS=all` on one shared runtime, **most of that surface disappears.** There
is one process to start, one `.env`, one image, one port. "Start SignalHive" becomes a config flag
and a router mount, not `docker compose up` in `products/signal-hive/`. The per-product step
machine in `setup.rs` — build vs pull, port probing, compose-running detection, health-wait,
then pair — is migration-era scaffolding for the twelve-service topology.

What survives is smaller and differently shaped:

- **Host-level start/stop of the single backend**, if HiveCore is to bring up the suite from a cold
  machine at all. This may reasonably become a systemd unit or a compose file the operator runs
  once, not an HTTP daemon.
- **`.env` mutation** for first-run credential capture — still a host-privilege operation the
  browser must not perform directly, and still the launcher's legitimate job.
- **Enable/disable a product**, which becomes a registry override plus a router remount rather than
  a container action.

Service-token pairing largely disappears too: in-process products share the backend's auth, so
there is no twelve-way token mesh to mint, rotate, store encrypted, and detect staleness in.

**Built:** the shared kernel records either `unified_in_process` or `standalone_network`
topology. Older records say `gateway_compatibility` for the second. Under the unified topology the per-product launcher lifecycle
routes fail explicitly as retired, while fleet-start routes report that mounted engines are already
running and `PATCHHIVE_PRODUCTS` owns enablement. The launcher remains only for products that run
as services of their own. A new Tendwright doesn't need it: see [First run](first-run.md).

---

## 6. Build order

0. **One registry — landed.** HiveCore reads `registry/products/*.toml`; `PRODUCT_CATALOG` is
   deleted, and identity, display metadata, safety posture, ports, and URLs come from the
   manifests. Invalid registry state fails startup. (B1)
1. **Materialize suite state — landed.** A background poller writes typed cycle, product, and run
   snapshot tables; normal control-plane and v3 reads are table reads with explicit unavailable
   evidence. (B2)
2. **Structured policy + reconciliation — landed, apart from one evaluator for all eight steps.**
   Allow, deny and opt-out are rows with a saved chain of reasons, and a GitHub sweep releases
   merged and closed committed reservations. (B4, B5)
3. **Approvals as objects.** Landed: exact durable subjects, atomic single-use claims, suite-run
   pending states, audit history, and the v3 operator inbox. (B3)
4. **The conductor — landed.** Mandates, concrete finding receipts, fingerprint dedup, leased work
   claims, exact approvals, resource admission, SignalHive discovery dispatch, RepoReaper handoff,
   TrustGate release enforcement, and outcome feedback are active. (B6)
5. **Cockpit and consolidation — landed for the unified runtime.** Shared typed kernel primitives
   live in `patchhive-product-core`; the cockpit exposes governance and outcome evidence; unified
   topology retires the per-product launcher lifecycle. Gateway compatibility remains available
   during migration.

Proactive PR reconciliation in **B5** closes the live capacity-leak gap in the current write path.

---

## 6a. Manifest safety flags are posture, not per-action promises

Settled 2026-07-25, after the conformance check produced a false positive.

`[safety]` in a product manifest describes the product's **posture** — the outer
boundary of what it may ever do. Per-action effect and approval types on `/capabilities` describe what a
**specific dispatch** does. They are different scopes, and the manifest is not a
promise that every action behaves identically.

Concretely, `requires_operator_approval = true` means *this product has actions that
require operator approval*, not *every mutating action requires approval*. Reading it
the strict way produced a false conformance failure against RepoMemory, which is the
clarifying case:

| Action | Approval policy | Role |
| --- | --- | --- |
| `capture_failguard_lesson` | yes | operator writes durable memory |
| `curate_memory` | yes | operator pins, softens, suppresses |
| `promote_failguard_candidate` | yes | operator promotes a candidate |
| `dismiss_failguard_candidate` | yes | operator rejects a candidate |
| `suggest_failguard_candidate` | **no** | machine queues for later review |

The first four change what RepoMemory durably believes and are correctly gated. The
fifth is the intake path: it creates a candidate that an operator must still promote
or dismiss, so the approval exists — one step later in the pipeline.

It also *cannot* require approval. `patchhive_product_core::repo_memory::submit_failguard_candidate`
is called unattended by TrustGate on `warn`/`block` reviews and by RepoReaper when
Smith rejects below `MIN_REVIEW_CONFIDENCE`. Gating it would stall the FailGuard loop
— incident → captured lesson → durable memory → future policy — at the first arrow,
silently, in the middle of autonomous runs.

**`ActionEffect` describes what the product itself changes.** Settled 2026-07-26;
made compiler-enforced 2026-08-01.

A call that causes another product to write is not what makes an action mutating.
TrustGate's `review_diff` submits a FailGuard candidate to RepoMemory on `warn` or
`block` and persists its review, so it explicitly `writes_local_state`: nothing
leaves PatchHive. RepoMemory's `suggest_failguard_candidate`, which receives it, also
`writes_local_state` because it writes RepoMemory's durable store.

The two are not in conflict once the subject is fixed: each action declares what *it*
changes, not what its call causes downstream. Reading it the other way would make
every product that talks to another product mutating, which erases the distinction
that matters — whether external state, meaning state outside PatchHive, was touched.

**Rules that follow:**

- Per-action types are authoritative for dispatch decisions. The kernel evaluates the
  action, never the product-level flag.
- Product-level flags are authoritative for registry, discovery, and operator-facing
  posture — "can this product ever open a PR", not "will this call open one".
- Conformance compares them as *existence* claims, not universals: a product claiming
  a capability none of its actions offer is drift; a product claiming a capability
  some of its actions offer is consistent.
- The inverse remains a real failure: an action exceeding the product's declared
  external posture — external/repository mutation under `read_only`, or a
  pull-request-opening repository effect when the manifest denies it — is critical.
  Local evidence persistence remains inside a read-only product's external boundary.

## 7. Settled questions

**First run:** one container and the setup pages in [First run](first-run.md), not an HTTP daemon.

**The kernel's location:** shared authority types and evaluators live in
`patchhive-product-core` beside `hivecore_policy`; HiveCore owns only persistence and orchestration.
