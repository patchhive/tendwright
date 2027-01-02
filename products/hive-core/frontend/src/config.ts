// Single source of truth for where the control plane lives.
// Nothing else in this app may read env directly, except @patchhivehq/ui/tendwright, which
// reads VITE_TENDWRIGHT. No secrets ship to the client. Empty means the server that sent
// this page, which is how the packaged image is built.
export const API: string = import.meta.env.VITE_API_URL ?? "http://localhost:8100";

export const API_KEY_STORAGE = "hive-core_api_key";
