import { tendwrightJson } from "@patchhivehq/ui/tendwright";

export interface GitHubConnection {
  configured: boolean;
  /** The token is set where the server is started, so a page cannot change it. */
  fixed: boolean;
  /** The account, when GitHub accepts the token. */
  login: string | null;
}

export function readGitHub(): Promise<GitHubConnection> {
  return tendwrightJson("/api/setup/github");
}

/** Save a token. The server saves only one that GitHub accepts. */
export function saveGitHub(token: string): Promise<GitHubConnection> {
  return tendwrightJson("/api/setup/github", { method: "PUT", body: JSON.stringify({ token }) });
}
