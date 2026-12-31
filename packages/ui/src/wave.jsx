// The hero's wave. It is decoration: it never moves, and says nothing about the work.
const LINES = 45;
const STEPS = 90;

function line(index) {
  const a = index / (LINES - 1);
  const points = [];
  for (let step = 0; step <= STEPS; step += 1) {
    const b = step / STEPS;
    const y = .62 + .52 * a
      - .44 * Math.exp(-(((b - .73 - a * .17) * 6) ** 2))
      - .2 * Math.exp(-(((b - .3 + a * .1) * 9) ** 2))
      + .055 * Math.sin(16 * b + 6 * a);
    points.push(`${(b * 1000).toFixed(1)} ${(y * 1000).toFixed(1)}`);
  }
  return `M${points.join("L")}`;
}

const PATHS = Array.from({ length: LINES }, (_, index) => line(index));

/** Fills the right side of the box around it, in that box's accent. */
export function Wave() {
  return (
    <svg aria-hidden="true" className="comb-wave" preserveAspectRatio="none" viewBox="0 0 1000 1000">
      <defs>
        <linearGradient gradientUnits="userSpaceOnUse" id="comb-wave" x1="0" x2="1000" y1="0" y2="0">
          <stop offset="0" stopColor="var(--accent)" stopOpacity="0" />
          <stop offset=".48" stopColor="var(--accent)" stopOpacity=".47" />
          <stop offset=".76" stopColor="var(--accent)" />
          <stop offset="1" stopColor="var(--accent)" stopOpacity=".27" />
        </linearGradient>
      </defs>
      <g fill="none" stroke="url(#comb-wave)" strokeWidth=".85">
        {PATHS.map((path) => <path d={path} key={path} vectorEffect="non-scaling-stroke" />)}
      </g>
    </svg>
  );
}
