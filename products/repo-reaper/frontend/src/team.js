// The squad's agents, as the form edits them and the server takes them.
import { ROLES } from "./words.js";

export const PROVIDERS = { codex: "Codex (ChatGPT subscription)", openai: "OpenAI / Compatible", anthropic: "Anthropic", gemini: "Gemini", groq: "Groq", openrouter: "OpenRouter", custom: "Custom OpenAI-compatible", ollama: "Ollama" };
const MODELS = { codex: "gpt-5.4", openai: "gpt-5.4-mini", anthropic: "claude-sonnet-4-6", gemini: "gemini-2.5-pro", groq: "llama-3.3-70b-versatile", openrouter: "openrouter/free", custom: "gpt-4.1-mini", ollama: "llama3.2" };
const ADDRESSES = { openrouter: "https://openrouter.ai/api/v1" };

export const DEFAULTS = { provider: "openai", model: MODELS.openai, base_url: "", api_key: "", bot_token: "", bot_user: "" };

/** Another provider brings its own model and address. An address that someone typed stays. */
export function withProvider(current, provider) {
  const next = { ...current, provider, model: MODELS[provider] || "" };
  // Codex has its own sign-in, and takes no key or address from here.
  if (provider === "codex") return { ...next, base_url: "", api_key: "" };
  const typed = current.base_url && current.base_url !== ADDRESSES[current.provider] ? current.base_url : "";
  return { ...next, base_url: ADDRESSES[provider] || typed };
}

export function newAgent(role) {
  const { name } = ROLES.find((known) => known.id === role);
  return { ...DEFAULTS, id: `${role}-${crypto.randomUUID().slice(0, 8)}`, name: `PatchHive ${name}`, role };
}

export function missingRoles(team) {
  return ROLES.filter((role) => !team.some((agent) => agent.role === role.id));
}

/** In the order that the work goes. The server keeps no order. */
export function inOrder(team) {
  const place = (agent) => ROLES.findIndex((role) => role.id === agent.role);
  return [...team].sort((left, right) => place(left) - place(right) || left.name.localeCompare(right.name));
}

export function withDefaults(agent, defaults) {
  const next = { ...agent, provider: defaults.provider, model: defaults.model || MODELS[defaults.provider] };
  const keys = defaults.provider === "codex" ? ["bot_token", "bot_user"] : ["base_url", "api_key", "bot_token", "bot_user"];
  for (const key of keys) if (defaults[key]) next[key] = defaults[key];
  return defaults.provider === "codex" ? { ...next, base_url: "", api_key: "", api_key_set: false } : next;
}

/** What the server takes. An empty key or token keeps the one that is saved. */
export function toSave(team) {
  return team.map(({ api_key_set: _key, bot_token_set: _token, ...agent }) => agent);
}

export function agentFields(agent, { named = true } = {}) {
  const codex = agent.provider === "codex";
  const secret = (isSet) => (isSet ? "Saved. Empty keeps it." : "Optional");
  return [
    ...(named ? [{ key: "name", label: "Name" }, { key: "role", label: "Role", type: "select", options: ROLES.map((role) => ({ value: role.id, label: role.name })) }] : []),
    { key: "provider", label: "Provider", type: "select", options: Object.entries(PROVIDERS).map(([value, label]) => ({ value, label })) },
    { key: "model", label: "Model", placeholder: "Any model name" },
    { key: "base_url", label: "Address", disabled: codex, placeholder: codex ? "Set by PatchHive Local AI" : "Only for your own endpoint" },
    { key: "api_key", label: "Provider key", type: "password", disabled: codex, placeholder: codex ? "Codex has its own sign-in" : secret(agent.api_key_set) },
    { key: "bot_token", label: "GitHub token", type: "password", placeholder: secret(agent.bot_token_set), help: "Only for an agent with its own GitHub account." },
    { key: "bot_user", label: "GitHub user", placeholder: "Optional" },
  ];
}
