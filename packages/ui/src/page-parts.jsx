import { useLayoutEffect, useId, useRef, useState } from "react";
import { Check, Copy, X } from "lucide-react";
import { Wave } from "./wave.jsx";

/** The box at the top of a page, with the wave. `aside` sits on the wave. */
export function Hero({ actions, aside, children, compact = false, icon: Icon, label, title }) {
  return (
    <section className="comb-hero" data-compact={compact || undefined} data-bare={!aside || undefined}>
      <Wave />
      <div className="comb-intro">
        <p className="comb-kicker">{Icon ? <Icon aria-hidden="true" size={17} /> : null}{label}</p>
        <h1>{title}</h1>
        {children ? <div className="comb-lead">{children}</div> : null}
        {actions ? <div className="comb-actions">{actions}</div> : null}
      </div>
      {aside}
    </section>
  );
}

/** Numbers across the page. A null value was not readable, and is never shown as zero. */
export function StatTiles({ tiles }) {
  return (
    <div className="comb-stats">
      {tiles.map(({ active, label, note, onClick, tone, value }) => {
        const Tag = onClick ? "button" : "div";
        return (
          <Tag aria-pressed={onClick && active !== undefined ? active : undefined} className="comb-stat" key={label} onClick={onClick} type={onClick ? "button" : undefined}>
            <span className="comb-stat-name"><span className="comb-tone" data-tone={tone} />{label}{note ? <small>{note}</small> : null}</span>
            <b data-unknown={value === null || undefined}>{value === null ? "Unknown" : value}</b>
          </Tag>
        );
      })}
    </div>
  );
}

export function Panel({ children, className = "", ...props }) {
  return <section className={`comb-panel ${className}`} {...props}>{children}</section>;
}

export function PanelHead({ children, note, title }) {
  return <div className="comb-panel-head"><div><h2>{title}</h2>{note ? <p>{note}</p> : null}</div>{children}</div>;
}

/** Tabs that swap one list. The arrow keys move between them. */
export function PanelTabs({ active, label, onChange, tabs }) {
  function onKeyDown(event) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const index = (tabs.findIndex((tab) => tab.id === active) + step + tabs.length) % tabs.length;
    onChange(tabs[index].id);
    event.currentTarget.children[index].focus();
  }
  return (
    <div aria-label={label} className="comb-tabs" onKeyDown={onKeyDown} role="tablist">
      {tabs.map((tab) => (
        <button aria-selected={tab.id === active} key={tab.id} onClick={() => onChange(tab.id)} role="tab" tabIndex={tab.id === active ? 0 : -1} type="button">
          {tab.label}{tab.count === undefined ? null : <span>{tab.count === null ? "?" : tab.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function State({ children, tone = "neutral" }) {
  return <span className="comb-state" data-tone={tone}>{children}</span>;
}

/** One line of a list. It is a link with `href`, a button with `onClick`, or plain text. */
export function Row({ detail, end, href, mark, onClick, title, ...props }) {
  const Tag = href ? "a" : onClick ? "button" : "div";
  return (
    <Tag className="comb-row" href={href} onClick={onClick} type={onClick && !href ? "button" : undefined} {...props}>
      {mark ? <span className="comb-row-mark">{mark}</span> : null}
      <span className="comb-row-text"><b>{title}</b>{detail ? <small>{detail}</small> : null}</span>
      {end}
    </Tag>
  );
}

/** Names and values. A missing value is unknown, and is never shown as zero. */
export function Facts({ facts }) {
  return <dl className="comb-facts">{facts.filter(Boolean).map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value ?? "Unknown"}</dd></div>)}</dl>;
}

export function CopyButton({ content, label, onError }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      onError?.("The browser did not allow copying.");
    }
  }
  return <button className="comb-button" data-small disabled={!content} onClick={copy} type="button">{copied ? <Check aria-hidden="true" size={14} /> : <Copy aria-hidden="true" size={14} />}{copied ? "Copied" : label}</button>;
}

export function EmptyNote({ children }) {
  return <div className="comb-empty">{children}</div>;
}

/**
 * A window over the page. The browser keeps focus inside it and gives it back afterwards.
 * Mark the field to start in with `data-autofocus`. React's own autoFocus runs before the
 * window is open, so it does nothing here.
 */
export function Dialog({ children, onClose, title }) {
  const box = useRef(null);
  const heading = useId();
  // A layout effect, because the browser gives the focus back only if the dialog closes while
  // it is still in the page.
  useLayoutEffect(() => {
    const dialog = box.current;
    if (!dialog.open) dialog.showModal();
    dialog.querySelector("[data-autofocus]")?.focus();
    return () => dialog.close();
  }, []);
  return (
    <dialog aria-labelledby={heading} className="comb-dialog" onCancel={(event) => { event.preventDefault(); onClose(); }} onClick={(event) => { if (event.target === box.current) onClose(); }} ref={box}>
      <div className="comb-dialog-body">
        <div className="comb-dialog-head"><h2 id={heading}>{title}</h2><button aria-label="Close" className="comb-icon-button" onClick={onClose} type="button"><X size={18} /></button></div>
        {children}
      </div>
    </dialog>
  );
}

/** The end of a page. Every time on a page is in the browser's own zone, and this names it. */
export function PageFooter({ name, job }) {
  return <footer className="comb-footer"><b>{name} by PatchHive</b><span>{job}</span><span>Autonomous maintenance suite</span><span>Times in {Intl.DateTimeFormat().resolvedOptions().timeZone.replaceAll("_", " ")}</span></footer>;
}
