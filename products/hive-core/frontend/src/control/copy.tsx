import { CopyButton } from "@patchhivehq/ui";

import { tell } from "@/shell/notices";

export function CopyText({ label, value }: { label: string; value: unknown }) {
  return <CopyButton content={typeof value === "string" ? value : JSON.stringify(value, null, 2)} label={label} onError={(message) => tell("bad", message)} />;
}
