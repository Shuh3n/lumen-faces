// Tiny drawings for the three ways of sharing. Decorative only: the card text says everything.
// They use the theme colors, so they follow light and dark.

const common = { width: 64, height: 48, viewBox: "0 0 64 48", "aria-hidden": true, focusable: false } as const;

/** A folder with a few photos inside. */
export function FoldersArt() {
  return (
    <svg {...common}>
      <path d="M4 10a4 4 0 0 1 4-4h14l5 6h29a4 4 0 0 1 4 4v24a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4Z" className="fill-primary" />
      <rect x="14" y="16" width="16" height="12" rx="2" className="fill-surface" transform="rotate(-6 22 22)" />
      <rect x="30" y="17" width="16" height="12" rx="2" className="fill-primary-soft" transform="rotate(5 38 23)" />
      <path d="M4 22h56v16a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4Z" className="fill-on-primary-soft opacity-30" />
    </svg>
  );
}

/** A printed sheet with a grid of photos. */
export function CollageArt() {
  const cells = [0, 1, 2].flatMap((row) => [0, 1, 2].map((col) => ({ row, col })));
  return (
    <svg {...common}>
      <rect x="8" y="2" width="48" height="44" rx="3" className="fill-surface stroke-border-strong" strokeWidth="2" />
      <rect x="13" y="6" width="22" height="3" rx="1.5" className="fill-primary" />
      {cells.map(({ row, col }) => (
        <rect
          key={`${row}-${col}`}
          x={13 + col * 13}
          y={13 + row * 10.5}
          width="11"
          height="8.5"
          rx="1.5"
          className={(row + col) % 2 === 0 ? "fill-primary" : "fill-primary-soft"}
        />
      ))}
    </svg>
  );
}

/** A file with a zipper. */
export function ZipArt() {
  return (
    <svg {...common}>
      <path d="M14 3h26l12 12v28a3 3 0 0 1-3 3H14a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z" className="fill-primary-soft stroke-primary" strokeWidth="2" />
      <path d="M40 3v12h12" className="fill-none stroke-primary" strokeWidth="2" strokeLinejoin="round" />
      <path d="M26 6v4M30 10v4M26 14v4M30 18v4M26 22v4M30 26v4" className="stroke-primary" strokeWidth="2.5" strokeLinecap="round" />
      <rect x="23" y="32" width="10" height="8" rx="2" className="fill-primary" />
    </svg>
  );
}
