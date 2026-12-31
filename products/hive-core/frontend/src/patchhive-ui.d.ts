// The shared package is plain JavaScript. These are the parts that HiveCore's pages use.

declare module "@patchhivehq/ui/tendwright" {
  export const IN_TENDWRIGHT: boolean;
  export function tendwrightFetch(url: string, options?: RequestInit): Promise<Response>;
  export function tendwrightJson<T>(url: string, options?: RequestInit): Promise<T>;
  export type Session =
    | { state: "signed-in" | "signed-out" }
    | { state: "new"; setupCodeRequired: boolean };
  export function readSession(): Promise<Session>;
  export function signIn(key: string): Promise<unknown>;
  export function createKey(setupCode?: string): Promise<string>;
  export function signOut(): Promise<Response>;
  export function pageAfterSignIn(search: string, origin: string): string | null;
  export function leaveIfSignedOut(): Promise<void>;
}

declare module "@patchhivehq/ui/suite-products" {
  export interface SuiteProduct {
    slug: string;
    name: string;
    job: string;
    icon: string;
  }
  export const SUITE_PRODUCTS: SuiteProduct[];
  export const HONEYCOMB_ROWS: string[][];
  export function suiteProduct(slug: string): SuiteProduct;
  export function productAddress(slug: string): string;
}

declare module "@patchhivehq/ui/honeycomb" {
  import type { HTMLAttributes, ReactNode } from "react";
  import type { SuiteProduct } from "@patchhivehq/ui/suite-products";
  export function ProductIcon(props: { product: SuiteProduct; size?: number }): ReactNode;
  export function Honeycomb(
    props: HTMLAttributes<HTMLDivElement> & { rows: string[][]; cell: (slug: string) => ReactNode },
  ): ReactNode;
}

declare module "@patchhivehq/ui" {
  import type { ReactNode } from "react";
  export function ThemeToggle(props: { className?: string }): ReactNode;
}
