import { useEffect, useMemo, useState } from "react";
import {
  AI_PROVIDERS,
  DEFAULT_PROVIDER_MODELS,
  modelListForProvider,
} from "./providerCatalog.js";
import { filterPatchHiveTextModels } from "./modelFilters.js";

export function normalizeFallbackModels(models) {
  if (!models || typeof models !== "object") return DEFAULT_PROVIDER_MODELS;
  return { ...DEFAULT_PROVIDER_MODELS, ...models };
}

export function providerModelStatusCopy(
  provider,
  status,
  loading,
  localGatewayConfigured,
  globalKeyConfigured,
) {
  if (loading) return "Loading models...";
  if (status?.error) return modelDiscoveryErrorCopy(status.error);
  if (status?.source === "patchhive-ai-local") return "Live models from PatchHive Local AI.";
  if (status?.source === "provider-api") return "Live models from provider API.";
  if (status?.source === "ollama") return "Live models from local Ollama.";
  if (status?.source === "static_fallback") return "Using fallback list because live discovery failed.";
  if (provider === "custom") return "Set a custom base URL, then pull models or type the model id manually.";
  if (provider === "openai" && localGatewayConfigured) return "Ready to discover models from PatchHive Local AI.";
  if (globalKeyConfigured) return "Ready to discover models with the saved global provider key.";
  return AI_PROVIDERS[provider]?.liveHint || "Using built-in provider model list.";
}

function redactedProviderError(message) {
  return String(message || "")
    .replace(/\b(sk-[A-Za-z0-9_-]{8,})\b/g, "sk-***")
    .replace(/\b(gsk_[A-Za-z0-9_-]{8,})\b/g, "gsk_***")
    .replace(/\b(AIza[A-Za-z0-9_-]{20,})\b/g, "AIza***")
    .replace(/([?&](?:key|api_key)=)[^&\s]+/gi, "$1***")
    .replace(/\b([A-Za-z0-9_-]{12,}\.[A-Za-z0-9_-]{12,}\.[A-Za-z0-9_-]{12,})\b/g, "***")
    .replace(/\s+/g, " ")
    .trim();
}

function modelDiscoveryErrorCopy(message) {
  const redacted = redactedProviderError(message);
  const lower = redacted.toLowerCase();

  if (lower.includes("no free models matched") || lower.includes("no pulled models matched")) {
    return redacted;
  }
  if (lower.includes("401") || lower.includes("unauthorized") || lower.includes("invalid_api_key") || lower.includes("incorrect api key")) {
    return "Model discovery failed: provider key was rejected.";
  }
  if (lower.includes("403") || lower.includes("forbidden")) {
    return "Model discovery failed: provider key does not have access.";
  }
  if (lower.includes("429") || lower.includes("rate limit")) {
    return "Model discovery paused: provider rate limit hit.";
  }
  if (lower.includes("timeout") || lower.includes("timed out")) {
    return "Model discovery timed out.";
  }
  if (lower.includes("network") || lower.includes("fetch failed") || lower.includes("could not load models")) {
    return "Model discovery failed: provider endpoint could not be reached.";
  }
  return redacted.length > 180 ? `${redacted.slice(0, 177)}...` : redacted;
}

function buildModelEndpoint(apiBase, modelsPath, provider) {
  return `${String(apiBase || "").replace(/\/$/, "")}${modelsPath}/${encodeURIComponent(provider)}`;
}

function modelTestStatusCopy(status, testing) {
  if (testing) return "Testing model...";
  if (!status?.message) return "";
  if (status.ok) {
    const latency = Number.isFinite(Number(status.latency_ms)) ? ` in ${status.latency_ms}ms` : "";
    return `${status.message}${latency}`;
  }
  if (status.kind === "rate_limited") return `Provider rate limited this model test: ${status.message}`;
  if (status.kind === "auth_error") return `Provider credentials failed: ${status.message}`;
  if (status.kind === "timeout") return `Provider timed out: ${status.message}`;
  return status.message;
}

function filteredModelStatusText(filteredCount) {
  if (!filteredCount) return "";
  return `${filteredCount} non-text/provider utility models hidden.`;
}

function agentFilteredStatusText(filteredCount) {
  if (!filteredCount) return "";
  return `${filteredCount} models hidden because their capabilities or metadata are not agent-ready.`;
}

export function useProviderModelDiscovery({
  apiBase,
  authToken = "",
  fetcher = fetch,
  provider,
  model = "",
  onModelChange = () => {},
  providerKey = "",
  baseUrl = "",
  fallbackModels,
  agentReadyOnly = false,
  freeOnly = false,
  modelsPath = "/models",
  localGatewayConfigured = false,
  globalKeyConfigured = false,
  autoLoad = true,
} = {}) {
  const mergedFallbackModels = useMemo(
    () => normalizeFallbackModels(fallbackModels),
    [fallbackModels],
  );
  const [liveModels, setLiveModels] = useState({});
  const [liveModelMetadata, setLiveModelMetadata] = useState({});
  const [modelStatus, setModelStatus] = useState({});
  const [loadingModels, setLoadingModels] = useState({});
  const [testStatus, setTestStatus] = useState({});
  const [testingModels, setTestingModels] = useState({});

  const rawModels = modelListForProvider(provider, liveModels, mergedFallbackModels);
  const modelMetadata = liveModelMetadata[provider] || {};
  const filteredModels = useMemo(
    () => filterPatchHiveTextModels(rawModels, { agentReadyOnly, freeOnly, metadata: modelMetadata }),
    [agentReadyOnly, freeOnly, modelMetadata, rawModels],
  );
  const models = filteredModels.models;
  const loading = !!loadingModels[provider];
  const status = modelStatus[provider] || {};
  const testing = !!testingModels[provider];
  const test = testStatus[provider] || {};

  const loadModels = async ({ includeProviderKey = false } = {}) => {
    if (!apiBase || !provider) return;

    const key = includeProviderKey ? String(providerKey || "").trim() : "";
    const base = includeProviderKey ? String(baseUrl || "").trim() : "";
    const shouldPost = !!key || !!base;
    setLoadingModels((current) => ({ ...current, [provider]: true }));

    try {
      const headers = {
        ...(authToken ? { "X-API-Key": authToken } : {}),
        ...(shouldPost ? { "Content-Type": "application/json" } : {}),
      };
      const response = await fetcher(buildModelEndpoint(apiBase, modelsPath, provider), {
        method: shouldPost ? "POST" : "GET",
        headers,
        body: shouldPost ? JSON.stringify({ api_key: key, base_url: base }) : undefined,
      });
      const data = await response.json().catch(() => ({}));
      const rawModels = Array.isArray(data.models) && data.models.length
        ? data.models
        : (mergedFallbackModels[provider] || []);
      const metadata = data.model_metadata && typeof data.model_metadata === "object"
        ? data.model_metadata
        : {};
      const filtered = filterPatchHiveTextModels(rawModels, { agentReadyOnly, freeOnly, metadata });
      const nextModels = filtered.models;

      setLiveModels((current) => ({ ...current, [provider]: rawModels }));
      setLiveModelMetadata((current) => ({ ...current, [provider]: metadata }));
      setModelStatus((current) => ({
        ...current,
        [provider]: {
          source: data.source || "static",
          error: data.error
            || (rawModels.length && !nextModels.length
              ? (agentReadyOnly
                ? "No models matched Agent-ready only. Turn it off or use manual model entry if needed."
                : freeOnly
                  ? "No free models matched PatchHive text/chat filters. Turn off Free only or use manual model entry if needed."
                  : "No pulled models matched PatchHive text/chat filters. Use manual model entry if needed.")
              : ""),
        },
      }));

      if (nextModels.length && !nextModels.includes(model)) {
        onModelChange(nextModels[0] || "");
      }
    } catch (error) {
      setModelStatus((current) => ({
        ...current,
        [provider]: {
          source: "static_fallback",
          error: `Could not load models: ${error.message || error}`,
        },
      }));
    } finally {
      setLoadingModels((current) => ({ ...current, [provider]: false }));
    }
  };

  const testModel = async () => {
    if (!apiBase || !provider || !model) return;

    const key = String(providerKey || "").trim();
    const base = String(baseUrl || "").trim();
    setTestingModels((current) => ({ ...current, [provider]: true }));

    try {
      const response = await fetcher(`${buildModelEndpoint(apiBase, modelsPath, provider)}/test`, {
        method: "POST",
        headers: {
          ...(authToken ? { "X-API-Key": authToken } : {}),
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ api_key: key, base_url: base, model }),
      });
      const data = await response.json().catch(() => ({}));
      setTestStatus((current) => ({
        ...current,
        [provider]: {
          ...data,
          ok: Boolean(data.ok),
          message: data.message || (response.ok ? "Model test finished." : "Model test failed."),
        },
      }));
    } catch (error) {
      setTestStatus((current) => ({
        ...current,
        [provider]: {
          ok: false,
          kind: "request_error",
          message: `Could not test model: ${error.message || error}`,
        },
      }));
    } finally {
      setTestingModels((current) => ({ ...current, [provider]: false }));
    }
  };

  useEffect(() => {
    if (!autoLoad) return;
    loadModels({ includeProviderKey: false });
    // Provider changes should auto-load global/local models. Per-provider typed keys
    // only travel after the user explicitly pulls the live list.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider, apiBase, authToken, localGatewayConfigured, globalKeyConfigured, autoLoad]);

  return {
    loadModels,
    loading,
    models,
    status,
    statusText: providerModelStatusCopy(
      provider,
      status,
      loading,
      localGatewayConfigured,
      globalKeyConfigured,
    ),
    filteredStatusText: filteredModelStatusText(filteredModels.dropped.length),
    agentFilteredStatusText: agentReadyOnly
      ? agentFilteredStatusText(filteredModels.agentHidden.length)
      : "",
    freeFilteredStatusText: freeOnly && filteredModels.freeHidden.length
      ? `${filteredModels.freeHidden.length} paid/metered models hidden by Free only.`
      : "",
    rawModelCount: rawModels.length,
    testModel,
    testing,
    testStatus: test,
    testStatusText: modelTestStatusCopy(test, testing),
  };
}
