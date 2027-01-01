# HiveCore Repository Safety and PR Budgets

**Status: partial.** Everything here is built, apart from a limit on how many pull requests are
opened in a day or a week ([#268](https://github.com/patchhive/tendwright/issues/268)) and the
saved decision for each operation that section 2 sketches.

HiveCore now owns operator-managed repository exclusions and trust flags, typed
repository-policy decisions, atomic per-product and suite-wide concurrent PR
reservations, reservation audit events, lease expiry, and manual release.
RepoReaper is the first enforcing consumer: it checks repository policy before
meaningful work, uses HiveCore trust to permit sandboxed test execution,
reserves capacity immediately before PR creation, and releases attempts that never
became a pull request. HiveCore itself releases the slot of a published pull request,
once GitHub shows it merged or closed.

The Registry now owns the verified repository-owner opt-out authority, and every
product except RepoMemory reads its public list. TrustGate, MergeKeeper, and
ReviewBee check the shared repository policy before they read or comment. Only
RepoReaper also reserves PR capacity.

This document records three suite-wide controls that gate autonomous outbound work:

1. a public repository-owner opt-out;
2. an operator-managed trusted-repository setting; and
3. hierarchical pull-request budgets owned by HiveCore.

These are control-plane policies, not product preferences. Products may keep
temporary local controls during migration, but the final authority should be
HiveCore and the shared backend so every product reaches the same decision.

## 1. Public repository opt-out

Repository owners can opt out of all PatchHive automation on the registry's own page.

### Implemented service surface

The registry (`services/patchhive-registry/`) keeps one record per repository, with GitHub's
repository id and the full history. It has these endpoints:

```text
POST   /v1/repository-opt-outs
DELETE /v1/repository-opt-outs/:owner/:repo
GET    /v1/public/repository-opt-outs
GET    /v1/sync/repository-opt-outs
```

The first two verify the presented GitHub identity and current administrator access. A
private repository is refused, because the list is public. `/opt-out` is the page for people: it
signs them in with GitHub, does the same check, and gives the token back.

Every product except RepoMemory, alone or in Tendwright, reads the public list itself
(`crates/patchhive-product-core/src/opt_out_list.rs`):

- The list gives the repository, its state and the time. It names no person and gives no reason.
- Withdrawn opt-outs stay on the list, so an install that missed the withdrawal still learns it.
- Each entry counts by itself. A broken one is counted as rejected and does not stop the
  others, and an unknown state counts as an opt-out.
- RepoReaper writes nothing to GitHub without a list from the last 24 hours. Before its first
  successful read it therefore writes nothing at all. Products that only read go on, with a
  warning in their startup checks.
- `PATCHHIVE_OPT_OUT_LIST=off` turns this off, and the startup checks say so. RepoReaper then
  writes only to repositories that its GitHub account administers.

The keyed `/v1/sync` feed holds the full record. It remains for installs older than the
public list.

The page at `/opt-out` (`services/patchhive-registry/src/opt_out_page.rs`):

1. takes the repository's name, and whether to opt out or withdraw an opt-out;
2. signs the requester in with GitHub, and asks for no access to code;
3. checks that they administer that repository; and
4. makes the change, and confirms it with the repository's exact name.

It works once the registry is online with its GitHub sign-in set up. See
[Hosting the registry](registry-hosting.md).

An arbitrary GitHub user must not be able to opt out somebody else's
repository. Organization-owned repositories must use the requester's actual
repository permission, not organization membership alone.

### Enforcement

`opt_out` is the strongest repository policy and cannot be overridden by a
trusted-repository setting, allowlist, schedule, approval, or remaining PR
budget.

Every product must check the canonical decision before it performs meaningful
repository automation, including:

- detailed issue or pull-request analysis;
- repository-content or security scanning;
- cloning or fetching;
- running tests;
- creating branches, commits, comments, issues, statuses, or pull requests;
- scheduling follow-up work; and
- dispatching another product against the repository.

Products may encounter a repository name during broad discovery, but once the
repository is known to be opted out they must stop before fetching or storing
detailed repository evidence.

Mutating actions must fail closed when the canonical opt-out decision cannot be
verified. Read-only discovery should skip the repository or leave a visible
`policy unavailable` result rather than treating an unavailable policy service
as permission.

Short-lived caching is acceptable for scale, but product runs must record the
policy decision, source, and evaluation time. Opt-out restoration should take
effect through the same API and audit path.

## 2. Suite-wide trusted repositories

HiveCore should own an operator-managed set of trusted repositories. Trust is
an explicit elevation for repos where the operator permits operations that are
blocked for unknown or untrusted repositories, such as:

- executing repository-provided test commands;
- using a broader sandbox profile;
- allowing longer test timeouts or larger resource budgets;
- enabling selected write-capable product actions; and
- permitting product-specific higher-risk operations that advertise a trust
  requirement.

Trust must never bypass:

- public repository opt-out;
- denylist policy;
- GitHub permission checks;
- TrustGate or validation failures;
- approval requirements;
- product or suite PR budgets; or
- product-specific safety boundaries.

The initial setting may be a repository-level boolean. The stored record should
leave room for future capability-specific grants so PatchHive can eventually
distinguish `tests allowed` from broader write authority without replacing the
policy model.

Every higher-risk action should ask HiveCore for a typed policy decision such
as:

```json
{
  "repository": "owner/repo",
  "operation": "execute_repository_tests",
  "decision": "allowed",
  "trusted": true,
  "opted_out": false,
  "policy_version": "...",
  "evaluated_at": "..."
}
```

The product must save that decision with its run evidence. A trusted repo is a
permission to attempt the operation under its normal sandbox and validation
rules, not evidence that the repository code is safe.

## 3. Hierarchical PR budgets

HiveCore should own two budget layers:

- **Per-product maximum:** configurable for each write-capable product, such as
  RepoReaper `5` or MergeKeeper `3`.
- **Suite-wide ceiling:** one number for all PatchHive products, such as `10`.

A product may reserve a PR slot only when both layers have capacity. Effective
capacity is always:

```text
min(product remaining, suite remaining)
```

If a product has five slots remaining but the suite has two, that product can
reserve at most two. A product maximum can never expand the suite ceiling.

### Atomic reservation, not check-then-write

The API does not let products independently read a count and then
decrement it. Concurrent products could all observe the same remaining slot.
HiveCore must perform the check and reservation atomically in one database
transaction.

Reservation lifecycle:

1. Product submits a reservation request with product, repo, run, and intended
   action.
2. HiveCore checks opt-out and product eligibility.
3. HiveCore atomically checks both budget layers and reserves one slot.
4. HiveCore returns a short-lived reservation ID.
5. Before the external write, the product advances the reservation to a durable
   `publishing` lease. Failure to acknowledge this transition blocks the write.
6. Product opens the PR, durably records its exact URL as a pending commit, and
   commits the HiveCore reservation. An uncertain acknowledgement retains the
   publishing slot and is retried from the durable product record.
7. If PR creation fails, the product first asks GitHub whether the PR exists after
   all. Only if it does not, it releases the reservation or publishing lease.
8. Expired pre-publication reservations are reclaimed automatically. Publishing
   leases remain conservative until acknowledgement or their longer safety lease.
9. HiveCore sweeps all committed reservations through GitHub and releases only an
   exact URL that is positively observed merged or closed, together with its outcome.
   No product releases the slot of a published PR.

Products must fail closed on PR creation when HiveCore cannot grant a
reservation. A UI-side counter is informative only; the backend reservation is
the authority.

The reservation API represents that authority as a tagged decision rather than
independent `granted` and optional-reservation fields. A `granted` decision always
contains the reservation and current usage evidence; a `denied` decision always
contains the reason, a typed repository-policy/product/suite limiting layer, and
the same usage evidence. The reservation itself has one tagged lifecycle:
`reserved`, `publishing`, `committed`, `released`, `expired`, or `unknown`. Contradictory or
unrecognized rows from the legacy string-column schema are preserved as
`unknown`, never normalized into an active or successful state. Failed reads of
limits, usage, or reservation history fail the request instead of substituting a
default ceiling, zero counts, or an empty list.

### What a maximum counts

A maximum counts **concurrent open PatchHive PR slots**:

- a committed slot stays consumed while the PatchHive-authored PR is open;
- merge or close releases the slot; and
- HiveCore periodically reconciles with GitHub's state.

This directly supports the requirement that PatchHive never has more than the
suite ceiling of active outbound PRs. Rolling daily or weekly creation limits
can be added later as a separate anti-spam guardrail; they should not be hidden
inside the concurrent-slot counter.

### Minimum budget state

HiveCore keeps durable records for:

- the single suite ceiling;
- each product maximum;
- active and expired reservations;
- committed PR URLs and current state;
- release/reconciliation reason; and
- an audit event for every grant, denial, commit, release, expiry, and repair.

Budget denials should be normal product evidence, not generic server errors.
The response should say whether the product limit or suite ceiling won and show
the next safe action.

## Policy order

For any write-capable repository action, the intended evaluation order is:

1. public repository opt-out;
2. operator denylist;
3. allowlist or directed-scope eligibility;
4. operation-specific trust requirement;
5. product safety and approval requirements;
6. per-product PR capacity;
7. suite-wide PR capacity; and
8. atomic reservation immediately before PR creation.

Earlier denials cannot be overridden by later grants. In particular, trust and
budget capacity never override opt-out.

## Ownership

- The registry hosts the repository-owner opt-out page and the canonical public
  list.
- HiveCore presents and manages suite trust settings and PR budgets.
- The shared backend owns policy evaluation, atomic budget state, and audit
  records.
- Products declare the operation they want, request a decision or reservation,
  obey it, and store the returned evidence with the run.

## Current implementation boundary

The local HiveCore policy and PR-budget controls are active when a product is
configured with `PATCHHIVE_HIVECORE_URL` and a matching service token or API
key. RepoReaper fails closed if that configured control plane cannot answer.
Without a HiveCore URL, RepoReaper deliberately retains standalone behavior so
independent product deployments do not become unusable by accident.

Every product refuses an excluded repository before it asks GitHub or an AI
anything about it, with or without HiveCore. RepoMemory refuses to read its
history, and still answers from what it saved earlier. A test calls every route
of every product that goes to a repository
(`services/patchhive-backend/tests/excluded_repositories.rs`).

An operator's own opt-out and a verified public one are kept apart. When the
owner takes the public one back, the operator's own still counts. A "please
stop" on a pull request counts whether that pull request is open or closed.

Not yet implemented: rolling daily or weekly creation-rate limits separate from concurrent
slots.
