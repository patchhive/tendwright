import { expect, it } from "vitest";

import { classify } from "./token-status";

const supported = { service_auth_supported: true, service_auth_known_scopes: ["actions:dispatch"] };

it("does not call a token missing when HiveCore needs none", () => {
  expect(classify({ ...supported, in_process_service_auth_enabled: true }).state).toBe("built_in");
  expect(classify(supported).state).toBe("missing");
  expect(classify({ ...supported, in_process_service_auth_enabled: true, service_auth_configured: true, service_auth_enabled: true, service_auth_expired: true }).state).toBe("expired");
});
