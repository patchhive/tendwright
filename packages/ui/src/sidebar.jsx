import { useState } from "react";
import { ChevronDown, ChevronUp, ChevronsLeft, ChevronsRight, GripVertical, LogOut, Moon, PanelLeftClose, Star, Sun, X } from "lucide-react";
import bee from "./brand/tendwright.webp";
import { ProductIcon } from "./honeycomb.jsx";
import { inSidebarOrder, movePin, readPins, savePins, togglePin } from "./sidebar-store.js";
import { SUITE_PRODUCTS, productAddress, suiteProduct } from "./suite-products.js";
import { attentionOf, isFailing } from "./suite-home.js";
import { usePatchHiveTheme } from "./theme.jsx";

/** Unknown is never drawn as healthy, and the words are always there for a screen reader. */
const STATUS_WORDS = { online: "healthy", degraded: "degraded", offline: "down", disabled: "switched off" };

export function statusWord(status) {
  return STATUS_WORDS[status] || "unknown";
}

/** The status of a product in use. One that answers, but fails again and again, is not healthy. */
export function productWord(product) {
  const word = statusWord(product.status);
  return word === "healthy" && isFailing(product) ? "failing" : word;
}

export function StatusDot({ status, word = statusWord(status) }) {
  return <span className="comb-dot" data-status={word}><span className="sr-only">{word}</span></span>;
}

export function Badge({ count, label, title }) {
  if (!count) return null;
  return <span className="comb-badge" title={title}>{count > 99 ? "99+" : count}<span className="sr-only"> {label}</span></span>;
}

/** Follow a link without loading a page, unless the person wants a new tab. */
function plainClick(event, action) {
  if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  action();
}

const SHOWN_SECTIONS = 5;

/** A long list shows its first few, so that the specialists below stay in sight. */
function Sections({ activeSection, onSection, sections, tip }) {
  const long = sections.length > SHOWN_SECTIONS + 2;
  const [all, setAll] = useState(() => !long || sections.findIndex((section) => section.id === activeSection) >= SHOWN_SECTIONS);
  const links = (all ? sections : sections.slice(0, SHOWN_SECTIONS)).map((section) => {
    const Icon = section.icon;
    const active = section.id === activeSection;
    return (
      <a
        aria-current={active ? "page" : undefined}
        className="comb-link comb-section"
        href={section.href || `?tab=${section.id}`}
        key={section.id}
        onClick={section.href ? undefined : (event) => plainClick(event, () => onSection(section.id))}
        {...tip(section.label)}
      >
        {Icon ? <Icon aria-hidden="true" size={17} /> : null}
        <span className="comb-text">{section.label}</span>
      </a>
    );
  });
  if (!long) return links;
  return (
    <>
      {links}
      <button aria-expanded={all} className="comb-link comb-section" onClick={() => setAll(!all)} type="button">
        {all ? <ChevronUp aria-hidden="true" size={17} /> : <ChevronDown aria-hidden="true" size={17} />}
        <span className="comb-text">{all ? "Show fewer" : `${sections.length - SHOWN_SECTIONS} more`}</span>
      </button>
    </>
  );
}

function Specialist({ children, current, onDrop, onMove, onPin, pinned, product, tip }) {
  const { counts, name, slug } = product;
  const failures = `${counts?.failed === 1 ? "failed run" : "failed runs"} in 24 hours`;
  const [over, setOver] = useState(false);
  const drag = pinned ? {
    draggable: true,
    onDragStart: (event) => { event.dataTransfer.setData("text/pin", slug); event.dataTransfer.effectAllowed = "move"; },
    onDragOver: (event) => { if (event.dataTransfer.types.includes("text/pin")) { event.preventDefault(); setOver(true); } },
    onDragLeave: () => setOver(false),
    onDrop: (event) => { event.preventDefault(); setOver(false); onDrop(event.dataTransfer.getData("text/pin"), slug); },
  } : {};
  return (
    <li data-product={slug}>
      <div className="comb-entry" data-over={over || undefined} {...drag}>
        <a aria-current={current ? "true" : undefined} className="comb-link" href={productAddress(slug)} {...tip(`${name}, ${productWord(product)}`)}>
          <ProductIcon product={product} size={19} />
          <span className="comb-text">{name}</span>
          <Badge count={counts?.failed} label={failures} title={`${counts?.failed} ${failures}`} />
          <StatusDot word={productWord(product)} />
        </a>
        <span className="comb-tools">
          {pinned ? (
            <button
              aria-label={`Move ${name}. Use the up and down arrow keys.`}
              className="comb-tool comb-grip"
              onKeyDown={(event) => {
                const step = { ArrowUp: -1, ArrowDown: 1 }[event.key];
                if (step) { event.preventDefault(); onMove(slug, step); }
              }}
              type="button"
            ><GripVertical size={14} /></button>
          ) : null}
          <button aria-label={pinned ? `Unpin ${name}` : `Pin ${name} to the top`} aria-pressed={pinned} className="comb-tool" onClick={() => onPin(slug)} type="button"><Star fill={pinned ? "currentColor" : "none"} size={14} /></button>
        </span>
      </div>
      {children}
    </li>
  );
}

/** Tendwright's list: HiveCore, then the specialists that are in use. */
function SuiteList({ productKey, sectionList, suite, tip }) {
  const [pins, setPins] = useState(readPins);
  const [said, setSaid] = useState("");
  const inUse = suite.products.filter((product) => product.enabled || product.slug === productKey);
  const specialists = inSidebarOrder(
    SUITE_PRODUCTS.flatMap((known) => inUse.filter((product) => product.slug === known.slug && known.slug !== "hive-core").map((product) => ({ ...known, ...product }))),
    pins,
  );
  const shownPins = specialists.filter((product) => pins.includes(product.slug)).map((product) => product.slug);
  const core = suiteProduct("hive-core");
  const attention = attentionOf(suite.home);

  const change = (next) => setPins(savePins(next));
  function step(slug, by) {
    const target = shownPins[shownPins.indexOf(slug) + by];
    if (!target) return;
    change(movePin(pins, slug, target));
    setSaid(`${suiteProduct(slug).name} is now number ${shownPins.indexOf(target) + 1} of ${shownPins.length}.`);
  }

  return (
    <>
      <ul>
        <li data-product="hive-core">
          <a aria-current={productKey === "hive-core" ? "true" : undefined} className="comb-link" href="/#home" {...tip(attention.total ? `HiveCore. Needs attention: ${attention.words}` : "HiveCore")}>
            <ProductIcon product={core} size={19} />
            <span className="comb-text">{core.name}</span>
            <Badge count={attention.total} label={`need attention: ${attention.words}`} title={`Needs attention: ${attention.words}`} />
          </a>
          {productKey === "hive-core" ? sectionList : null}
        </li>
      </ul>
      <p className="comb-label comb-text">Specialists <span>{specialists.length || ""}</span></p>
      {suite.failed ? <p className="comb-note comb-text" role="status">HiveCore is not reachable, so each status is unknown.</p> : null}
      <ul>
        {specialists.map((product) => {
          const current = product.slug === productKey;
          return (
            <Specialist
              current={current}
              key={product.slug}
              onDrop={(moved, target) => change(movePin(pins, moved, target))}
              onMove={step}
              onPin={(slug) => change(togglePin(pins, slug))}
              pinned={pins.includes(product.slug)}
              product={product}
              tip={tip}
            >{current ? sectionList : null}</Specialist>
          );
        })}
      </ul>
      <p aria-live="polite" className="sr-only">{said}</p>
    </>
  );
}

/**
 * One sidebar for both kinds of install. With `suite` it lists Tendwright's products.
 * Without, it shows one product and names no other.
 */
export function Sidebar({ activeSection, drawer, icon: Icon, name, onChangeState, onClose, onSection, onSignOut, productKey, sections, state, suite }) {
  const { dark, toggleTheme } = usePatchHiveTheme();
  const [hint, setHint] = useState(null);
  const compact = state === "compact" && !drawer;

  // The list scrolls, which would cut off a label drawn inside it.
  const tip = (text) => {
    if (!compact) return {};
    const show = (event) => {
      const box = event.currentTarget.getBoundingClientRect();
      setHint({ text, top: box.top + box.height / 2 });
    };
    const hide = () => setHint(null);
    return { "aria-label": text, onMouseEnter: show, onMouseLeave: hide, onFocus: show, onBlur: hide };
  };
  const choose = (id) => { onSection(id); onClose(); };
  const sectionList = sections.length ? <div className="comb-sections"><Sections activeSection={activeSection} onSection={choose} sections={sections} tip={tip} /></div> : null;
  const themeWords = dark ? "Light theme" : "Dark theme";

  return (
    <aside className="comb-side" id="comb-side">
      <div className="comb-brand">
        {suite
          ? <a aria-label="Tendwright" className="comb-brand-link" href="/#home"><img alt="" height="44" src={bee} width="44" /><span className="comb-text comb-wordmark">Tend<b>wright</b></span></a>
          : <span className="comb-brand-link"><span className="comb-mark"><Icon aria-hidden="true" size={19} /></span><span className="comb-text comb-wordmark">{name}</span></span>}
        {drawer ? <button aria-label="Close the menu" className="comb-icon-button" onClick={onClose} type="button"><X size={18} /></button> : null}
      </div>
      <nav aria-label={suite ? "Tendwright" : name} className="comb-nav" onScroll={() => setHint(null)}>
        {suite ? <SuiteList productKey={productKey} sectionList={compact ? null : sectionList} suite={suite} tip={tip} /> : sectionList}
      </nav>
      <div className="comb-foot">
        <button className="comb-link" onClick={toggleTheme} type="button" {...tip(themeWords)}>{dark ? <Sun aria-hidden="true" size={17} /> : <Moon aria-hidden="true" size={17} />}<span className="comb-text">{themeWords}</span></button>
        {onSignOut ? <button className="comb-link" onClick={onSignOut} type="button" {...tip("Sign out")}><LogOut aria-hidden="true" size={17} /><span className="comb-text">Sign out</span></button> : null}
        {drawer ? null : (
          <div className="comb-collapse">
            <button className="comb-link" onClick={() => { setHint(null); onChangeState(compact ? "expanded" : "compact"); }} type="button" {...tip("Expand the menu")}>{compact ? <ChevronsRight aria-hidden="true" size={17} /> : <ChevronsLeft aria-hidden="true" size={17} />}<span className="comb-text">Collapse</span></button>
            <button aria-label="Hide the menu" className="comb-icon-button" onClick={() => onChangeState("hidden")} title={compact ? undefined : "Hide the menu (Ctrl+B or ⌘B)"} type="button" {...tip("Hide the menu")}><PanelLeftClose size={17} /></button>
          </div>
        )}
      </div>
      {hint ? <span aria-hidden="true" className="comb-hint" style={{ top: hint.top }}>{hint.text}</span> : null}
    </aside>
  );
}
