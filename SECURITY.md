# Security Policy

PatchHive is currently alpha software. Treat local PatchHive deployments as
operator-controlled development systems unless a product README explicitly says
otherwise.

## Reporting Security Issues

Do not open public issues for vulnerabilities, leaked credentials, or security
findings that include private details.

Report them privately on GitHub:

1. Open [Report a vulnerability](https://github.com/patchhive/tendwright/security/advisories/new).
   Only you and the maintainer can read it.
2. If that page doesn't work for you, open an issue that asks for a private contact,
   without any details.

Include:

- affected product, package, crate, or service
- commit SHA or version
- short reproduction steps
- impact and affected trust boundary
- whether credentials, private repos, or local files are involved

## Secret Handling Rules

PatchHive products must not commit or log:

- GitHub tokens
- AI provider keys
- product API keys
- service tokens
- suite bootstrap secrets
- local `.env` files
- SQLite runtime databases
- private repository names in public demo fixtures
- raw product logs containing user or repository data

Use `.env.example` files for placeholders only. Use obviously fake values such
as `github_pat_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`, `replace-me`, or empty variables.

## Supported Security Scope

For now, security review covers the current `main` branch. Standalone exported
product repositories are generated from this monorepo and should be checked
against the matching monorepo commit when possible.

PatchHive does not currently offer a bug bounty.
