import type { ReactNode } from "react";
import { ThemeToggle } from "@patchhivehq/ui";

import lockup from "./brand/tendwright-full.webp";

/** Tendwright's own picture beside a form: setup and sign-in. */
export function BrandFrame({ children }: { children: ReactNode }) {
  return (
    <div className="brand-frame">
      <div className="brand-panel">
        <img alt="Tendwright by PatchHive" src={lockup} />
      </div>
      <main className="brand-form">
        <ThemeToggle className="brand-theme" />
        <div className="brand-column">{children}</div>
      </main>
    </div>
  );
}

export function Problem({ children }: { children: ReactNode }) {
  return children ? (
    <p className="problem" role="alert">
      {children}
    </p>
  ) : null;
}

export function messageOf(cause: unknown): string {
  return cause instanceof Error ? cause.message : "Something went wrong.";
}
