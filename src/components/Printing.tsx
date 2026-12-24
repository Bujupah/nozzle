import { cn } from "@/lib/utils";

const LAYERS = [29, 23, 17];

/** A nozzle laying one layer after another, for as long as something is being made. */
export function Printing({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 48 34" className={cn("printing", className)} aria-hidden>
      {LAYERS.map((y, i) => (
        <path
          key={y}
          className={`printing-layer-${i + 1}`}
          d={i % 2 === 0 ? `M8 ${y}H40` : `M40 ${y}H8`}
          pathLength={1}
          fill="none"
          stroke="#ff6a35"
          strokeWidth="5"
          strokeLinecap="round"
        />
      ))}
      <path
        className="printing-nozzle"
        d="M-5 -15H5A1.5 1.5 0 0 1 6.5 -13.5V-7L2.2 -1A2 2 0 0 1 .6 0H-.6A2 2 0 0 1 -2.2 -1L-6.5 -7V-13.5A1.5 1.5 0 0 1 -5 -15Z"
        fill="var(--primary)"
      />
    </svg>
  );
}
