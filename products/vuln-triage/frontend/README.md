# VulnTriage UI

The page of VulnTriage, built from the shared parts in `packages/ui`.

- `product.js`: words, form, filters and history
- `locks.js`: what is worked out from a scan, without JSX, tested with `npm test`
- `wall.jsx`: the map of how close each problem is to the outside world
- `workspace.jsx`: the chosen problem, the fixes that are ready, what changed, and the whole list

```bash
npm install
npm run dev
```

The development server listens on `http://127.0.0.1:5181` and talks to the
unified backend on port 8100 by default. To use the standalone backend on port
8110, start the frontend with `VITE_API_URL=/api npm run dev`; Vite proxies
`/api` to that backend.

Docker runs this frontend by default. Do the one-time Docker setup in
[../README.md](../README.md#docker) first, then run this from `products/vuln-triage`:

```bash
docker compose up --build backend frontend
```

The Docker UI is available at `http://localhost:5181`. The direct Vite
development server remains available at `http://127.0.0.1:5181`.
