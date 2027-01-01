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
  export function HoneycombName(props: { name: string }): ReactNode;
}

declare module "@patchhivehq/ui/sidebar" {
  import type { ReactNode } from "react";
  import type { HomeProduct } from "@patchhivehq/ui/suite-home";
  export type StatusWord = "healthy" | "degraded" | "failing" | "down" | "unknown";
  /** A product that is switched off gives other words. Only one in use has a status. */
  export function statusWord(status: string): StatusWord;
  export function productWord(product: HomeProduct): StatusWord;
  export function StatusDot(props: { status?: string; word?: StatusWord }): ReactNode;
}

declare module "@patchhivehq/ui/repository-choice" {
  export function inRepository(name: string | null | undefined, chosen: string): boolean;
  export function useRepositoryChoice(key?: string): [string, (name: string) => void];
}

declare module "@patchhivehq/ui/sidebar-store" {
  export function rememberWorkspace(slug: string): void;
  export function workspaceToReopen(address: { search: string; hash: string }): string | null;
}

declare module "@patchhivehq/ui/suite-home" {
  export interface RunCounts {
    running: number;
    waiting: number;
    started: number;
    completed: number;
    failed: number;
    /** The newest runs of the last day that failed one after the other. */
    failed_in_a_row: number;
    at_least: boolean;
  }
  export interface HomeProduct {
    slug: string;
    enabled: boolean;
    status: string;
    latency_ms: number | null;
    counts: RunCounts | null;
  }
  export interface HomeRun {
    product: string;
    id: string;
    lifecycle_status: string;
    /** The product's own word for the state. */
    status: string;
    title: string;
    summary: string;
    repository: string | null;
    created_at: string;
  }
  /** A job that runs at this moment. */
  export interface HomeJob {
    product: string;
    repository: string | null;
    started_at: string;
  }
  /** Null stands for what could not be read. */
  export interface SuiteHome {
    observed_at: string | null;
    products: HomeProduct[];
    working: HomeJob[];
    runs: HomeRun[];
    approvals: { id: string; product: string; action: string; repository: string | null; created_at: string }[] | null;
    messages: { id: string; product: string; repository: string; number: number; author: string; received_at: string }[] | null;
    pause: string | null;
    /** Why the emergency stop is on, or an empty text when it is not. */
    emergency_stop: string | null;
  }
  export interface SuiteRead {
    home: SuiteHome | null;
    products: HomeProduct[];
    failed: boolean;
    refresh: () => Promise<void>;
  }
  export interface Attention {
    /** Null when nothing could be read. */
    total: number | null;
    /** What the total is made of. */
    words: string;
    down?: HomeProduct[];
    failed?: HomeProduct[];
  }
  export function attentionOf(home: SuiteHome | null): Attention;
  export const FAILING_STREAK: number;
  export function useSuiteHome(on?: boolean, every?: number): SuiteRead;
}

declare module "@patchhivehq/ui" {
  import type { ComponentType, HTMLAttributes, ReactNode } from "react";
  import type { SuiteRead } from "@patchhivehq/ui/suite-home";
  type Icon = ComponentType<{ size: number }>;
  type Tone = string;
  export { StatusDot } from "@patchhivehq/ui/sidebar";
  export function ThemeToggle(props: { className?: string }): ReactNode;
  export function AppFrame(props: {
    activeSection?: string;
    children: ReactNode;
    header?: ReactNode;
    name: string;
    productKey: string;
    icon?: Icon;
    onSignOut?: () => void;
    sections?: { id: string; label: string; icon?: unknown; href?: string }[];
    suite?: SuiteRead;
  }): ReactNode;
  export function Hero(props: { actions?: ReactNode; aside?: ReactNode; children?: ReactNode; compact?: boolean; icon?: Icon; label: ReactNode; title: ReactNode }): ReactNode;
  export function StatTiles(props: {
    tiles: { active?: boolean; label: string; note?: string | null; onClick?: () => void; tone?: Tone; value?: number | string | null }[];
  }): ReactNode;
  export function Panel(props: HTMLAttributes<HTMLElement>): ReactNode;
  export function PanelTabs(props: { active: string; label: string; onChange: (id: string) => void; tabs: { id: string; label: string; count?: number | null }[] }): ReactNode;
  export function Row(props: Omit<HTMLAttributes<HTMLElement>, "title"> & { detail?: ReactNode; end?: ReactNode; href?: string; mark?: ReactNode; title: ReactNode; "data-product"?: string }): ReactNode;
  export function State(props: { children: ReactNode; tone?: Tone }): ReactNode;
  export function PageFooter(props: { name: string; job: string }): ReactNode;
  export function EmptyNote(props: { children: ReactNode }): ReactNode;
  export function RepositoryPicker(props: { chosen: string; names: (string | null)[]; onChoose: (name: string) => void; onOther?: () => void }): ReactNode;
  export function SearchField(props: { label: string; onChange: (value: string) => void; value: string }): ReactNode;
  export function PanelHead(props: { children?: ReactNode; note?: ReactNode; title: ReactNode }): ReactNode;
  /** A value of null or undefined reads as unknown. */
  export function Facts(props: { facts: [string, ReactNode][] }): ReactNode;
  export function CopyButton(props: { content: string; label: string; onError?: (message: string) => void }): ReactNode;
  export function OutsideLink(props: { children: ReactNode; href: string }): ReactNode;
  export function MoreList<T>(props: { empty: ReactNode; first?: number; items: T[]; more?: number; noun: string; renderItem: (item: T) => ReactNode; resetKey?: string }): ReactNode;
  type View = Record<string, string>;
  export interface SavedViews { view: View; updateView: (key: string, value: string) => void; resetView: () => void; saveView: (name: string) => boolean; applyView: (name: string) => void; deleteView: (name: string) => void; savedViews: { name: string; view: View }[] }
  export function useSavedDashboardViews(props: { storageKey: string; defaultView: View }): SavedViews;
  export function ListControls(props: {
    filters: { key: string; label: string; value: string; options: { value: string; label: string }[] }[];
    onQuery: (query: string) => void;
    onReset: () => void;
    query: string;
    searchLabel: string;
    sortOptions: { value: string; label: string }[];
    views: SavedViews;
  }): ReactNode;
  export function Dialog(props: { children: ReactNode; onClose: () => void; title: string }): ReactNode;
  export function age(value: string): string;
}

declare module "*.webp" {
  const address: string;
  export default address;
}
