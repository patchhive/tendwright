# Architecture

This package has two gateways with the same localhost API:

- **Node** (`src/`): one process with the official Codex and Copilot SDKs. `npm run start:ai-local` and
  Tendwright start this one.
- **Rust** (`rust-gateway/`): a Rust server that keeps the SDKs in Node adapters, which it runs as child
  processes. `npm run dev:ai-local-rust` starts it.

Products talk to either one the same way. The rest of this page is about the Rust gateway and its adapters,
unless it says otherwise.

## Layout

```text
packages/ai-local/
  src/                         Node gateway
  contracts/
    adapter-v1.md             JSON contract between Rust and Node adapters
  rust-gateway/
    README.md                 responsibility and implementation notes
  adapters/
    codex/
      README.md               Node adapter using @openai/codex-sdk
    copilot/
      README.md               Node adapter using @github/copilot-sdk
```

## Responsibilities

### Rust Gateway

Home: `packages/ai-local/rust-gateway/`

Owns:

- `GET /health`
- `GET /v1/models`
- `POST /v1/chat/completions`
- `POST /v1/responses`
- config loading
- request normalization
- provider routing and fallback
- timeouts
- logs
- adapter child-process lifecycle

Does not own:

- Codex OAuth flow
- Copilot login flow
- provider-specific SDK logic

### Node Codex Adapter

Home: `packages/ai-local/adapters/codex/`

Owns:

- local Codex SDK startup
- user login/session reuse through the official Codex auth flow
- model execution
- converting SDK results into the shared adapter protocol

Depends on `@openai/codex-sdk`

### Node Copilot Adapter

Home: `packages/ai-local/adapters/copilot/`

Owns:

- local Copilot SDK startup
- GitHub/Copilot logged-in user flow
- model execution
- converting SDK results into the shared adapter protocol

Depends on `@github/copilot-sdk` and `@github/copilot`

## Process Model

The Rust gateway runs the adapters as child processes and keeps them. Each provider has a small pool of them.
Requests go over stdin and stdout as JSON. The gateway tracks health, restarts and timeouts. An adapter that
hangs or fails is started again, and the request goes to the next provider.

Why child processes instead of separate local HTTP servers:

- fewer ports
- simpler local security story
- easier lifecycle management
- simpler logs
- avoids one more network hop

## External API

Both gateways offer:

- `GET /health`
- `GET /v1/models`
- `POST /v1/chat/completions`
- `POST /v1/responses`

## Internal Adapter Protocol

The Rust gateway and Node adapters speak newline-delimited JSON messages.

Contract lives in [adapter-v1.md](contracts/adapter-v1.md).

Core methods:

- `initialize`
- `health`
- `list_models`
- `complete`
- `shutdown`

This keeps the seam small enough that we can swap implementations without moving the product-facing API.

## Request Flow

Example `chat/completions` request flow:

1. Product sends OpenAI-compatible request to Rust gateway.
2. Rust normalizes it into a provider-agnostic internal request.
3. Rust chooses provider order, such as `codex -> copilot`.
4. Rust sends `complete` to `codex-adapter`.
5. If Codex succeeds, Rust maps the result back to OpenAI-compatible JSON and returns it.
6. If Codex fails, Rust records the failure and tries `copilot-adapter`.

## Why Node is still the default

The Rust gateway has every route, fallback, restarts and timeouts. Before it replaces the Node gateway, its
answers have to be compared with the Node gateway's, and RepoReaper has to run against it unchanged.

## What We Should Not Do

- Reimplement Codex auth in Rust
- Reimplement Copilot auth in Rust
- Make each PatchHive product know about multiple providers directly
- Expose the adapter processes as public network services
