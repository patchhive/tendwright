# Public Release Readiness

> **Archived. This describes the repository on 2026-06-30, not now.** It has been public since.
> The commands at the end can still be used on a fresh clone.

Updated: June 30, 2026

This note tracks the hardening pass before making the PatchHive monorepo public.
The goal is to reduce accidental exposure risk, not to claim a formal security
audit.

## Current Result

The current tracked tree is clear of obvious committed secrets.

Checks performed:

- Fresh clone to `/tmp/patchhive-public-audit-20260630`.
- `git fsck --full` on the fresh clone passed.
- Strict high-entropy scans found no current tracked GitHub tokens, OpenAI-style
  keys, AWS access keys, or private key blocks.
- Fresh clone contained no tracked `.env`, SQLite database, PEM/key, or oversized
  files.
- Broad current-tree scans only flagged `.env.example` placeholders and
  documentation examples.
- Local working copy contains ignored `.env` and SQLite runtime files; these are
  not tracked and are covered by `.gitignore`.
- `npm audit` reports 0 vulnerabilities after refreshing the root lockfile and
  moving frontend dev tooling to Vite 8.
- HiveCore frontend builds successfully on the upgraded Vite toolchain.
- Suite drift check passes.

Important local note:

- The existing working clone has missing historical tree objects reported by
  `git fsck`. A fresh clone from origin is healthy. Use a fresh clone for final
  history-sensitive checks before changing repository visibility.

## Added Guardrails

- Broadened `.gitignore` for local secret-like files:
  `.env.*`, `.npmrc`, `.netrc`, key/certificate bundles, local GitHub/AWS state,
  and `secrets/`.
- Added `SECURITY.md`.
- Added `CONTRIBUTING.md`.
- Added top-level MIT `LICENSE`.
- Added MIT package metadata to shared npm packages, Rust services, product
  backends, and the product starter.
- Bumped suite frontend dev tooling from Vite 5 to Vite 8 to clear known Vite
  and esbuild dev-server advisories.

## Known Public-Release Blockers

### GitHub Repository Settings

Before making the repository public:

- Enable GitHub secret scanning if available.
- Enable private vulnerability reporting if available.
- Confirm branch protection expectations for `main`.
- Confirm Actions permissions are not overly broad.
- Confirm Dependabot/security alerts are enabled if desired.

Current CLI limitation:

- The available GitHub token has push access but not admin access to
  `patchhive/tendwright`.
- Repository-level settings and visibility changes must be completed by an
  admin in GitHub settings, or by rerunning the relevant `gh api` calls with an
  admin-capable token.

### Public Narrative

Before wider announcement:

- Keep the README clear that PatchHive is alpha / personal-use-first.
- Keep deployment credentials, private registry config, customer data, and local
  runtime files outside git.

## Recommended Final Command Checklist

Run from a fresh clone:

```bash
git fsck --full
rg -l -I -P --hidden --glob '!.git/**' --glob '!**/target/**' --glob '!node_modules/**' 'github_pat_[A-Za-z0-9_]{60,}|ghp_[A-Za-z0-9]{36,}|gho_[A-Za-z0-9]{36,}|ghs_[A-Za-z0-9]{36,}|glpat-[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9]{48,}|AKIA[0-9A-Z]{16}|-----BEGIN (RSA |OPENSSH |EC |DSA |PRIVATE )?PRIVATE KEY-----'
find . -path ./.git -prune -o -type f \( -name '.env' -o -name '*.db' -o -name '*.db-shm' -o -name '*.db-wal' -o -name '*.sqlite' -o -name '*.sqlite3' -o -name '*.pem' -o -name '*.key' \) -print
npm audit
npm --prefix products/hive-core/frontend run build
npm run check:suite-drift
```

Expected output for the strict secret scan and tracked local-runtime file scan is
empty.
