// The settings of a scan. `discovery` ones matter only when no repository is named.
export const FIELDS = [
  { key: "target_repo", label: "Repository", placeholder: "owner/repository", primary: true, help: "Leave it empty to search GitHub with the settings below." },
  { key: "search_query", label: "Search GitHub for", placeholder: "archived:false good first issues", discovery: true },
  { key: "topics", label: "Topics", placeholder: "developer-tools, maintenance", discovery: true, help: "Separate them with commas." },
  { key: "languages", label: "Languages", placeholder: "rust, typescript, python", discovery: true, help: "Separate them with commas." },
  { key: "min_stars", label: "Minimum stars", type: "number", min: 1, max: 1_000_000, discovery: true },
  { key: "max_repos", label: "Most repositories", type: "number", min: 1, max: 25, discovery: true, help: "1 to 25 for a search." },
  { key: "issues_per_repo", label: "Issues per repository", type: "number", min: 5, max: 100, help: "5 to 100." },
  { key: "stale_days", label: "Stale after days", type: "number", min: 1, max: 730, help: "1 to 730." },
];
