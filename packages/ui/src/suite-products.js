// The twelve products as Tendwright's own pages show them. Each `icon` is the path of a
// 24 by 24 line drawing.

export const SUITE_PRODUCTS = [
  { slug: "hive-core", name: "HiveCore", job: "Suite control plane", icon: "M12 2 21 7V17L12 22 3 17V7Z" },
  { slug: "merge-keeper", name: "MergeKeeper", job: "Merge readiness", icon: "M6 8V21M6 8A3 3 0 1 1 6.1 8M6 8Q6 12 12 12T18 16M18 16A3 3 0 1 0 18.1 16" },
  { slug: "repo-reaper", name: "RepoReaper", job: "Autonomous fixes", icon: "M8 21V17A8 8 0 1 1 16 17V21ZM9 10A1 1 0 1 0 9.1 10M15 10A1 1 0 1 0 15.1 10M12 18V21" },
  { slug: "signal-hive", name: "SignalHive", job: "Issue discovery", icon: "M12 12 20 4M19 9A8 8 0 1 1 15 5M15 12A3 3 0 1 1 12 9" },
  { slug: "release-sentry", name: "ReleaseSentry", job: "Release readiness", icon: "M7 14Q10 3 21 3Q21 14 10 17ZM8 10 4 10 2 14 7 14M14 16 14 20 10 22 10 17M6 18 3 21M15 9H15.2" },
  { slug: "trust-gate", name: "TrustGate", job: "Diff policy", icon: "M12 2 21 6V11Q21 18 12 22Q3 18 3 11V6ZM8 12L11 15 16 9" },
  { slug: "flake-sting", name: "FlakeSting", job: "Flaky CI detection", icon: "M7 8H17V16A5 5 0 0 1 7 16ZM9 8V5H15V8M7 11 3 8M17 11 21 8M7 15H2M17 15H22M7 18 4 21M17 18 20 21M12 13V21" },
  { slug: "repo-memory", name: "RepoMemory", job: "Lessons and guardrails", icon: "M12 5Q8 0 5 6Q1 8 4 12Q0 17 6 18Q8 24 12 20ZM12 5H18M12 12H21M12 19H18M4 12H8M9 8V5" },
  { slug: "vuln-triage", name: "VulnTriage", job: "Security triage", icon: "M5 11H19V21H5ZM8 11V7A4 4 0 0 1 15.6 5.2M12 15V17.5" },
  { slug: "review-bee", name: "ReviewBee", job: "Review feedback", icon: "M3 4H21V17H9L3 21ZM7 8H17M7 12H14" },
  { slug: "dep-triage", name: "DepTriage", job: "Dependency triage", icon: "M12 2 21 7V17L12 22 3 17V7ZM3 7 12 12 21 7M12 12V22M7 5 16 10" },
  { slug: "refactor-scout", name: "RefactorScout", job: "Refactor planning", icon: "M12 2A10 10 0 1 0 12.01 2M16 8 14 14 8 16 10 10Z" },
];

/** The honeycomb. Neighbors never have similar colors. */
export const HONEYCOMB_ROWS = [
  ["release-sentry", "flake-sting"],
  ["merge-keeper", "trust-gate", "review-bee"],
  ["vuln-triage", "hive-core", "repo-reaper", "signal-hive"],
  ["repo-memory", "dep-triage", "refactor-scout"],
];

export function suiteProduct(slug) {
  return SUITE_PRODUCTS.find((product) => product.slug === slug);
}

export function productAddress(slug) {
  return slug === "hive-core" ? "/" : `/apps/${slug}/`;
}
