/** One product's line drawing, in the color of the text around it. */
export function ProductIcon({ product, size = 20, strokeWidth = 1.75 }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={strokeWidth} strokeLinecap="round" strokeLinejoin="round">
      <path d={product.icon} />
    </svg>
  );
}

/** Rows of six-sided cells. `cell` draws one product, given its slug. */
export function Honeycomb({ rows, cell, className = "", ...props }) {
  return (
    <div className={`honeycomb ${className}`} {...props}>
      {rows.map((row) => <div className="honeycomb-row" key={row.join()}>{row.map(cell)}</div>)}
    </div>
  );
}
