// Adapted from https://uiarc.dev/r/empty-states.json (MIT, see ../LICENSE).
// Only the map scene is needed. The caller owns completion and replaces it with real content.
import { motion, useReducedMotion } from "framer-motion";
import { Button } from "../../shadcn/button";

interface NotFoundProps {
  title: string;
  action: string;
  busy: boolean;
  onAction: () => void;
}

export function NotFound({ title, action, busy, onAction }: NotFoundProps) {
  const reduced = useReducedMotion();
  return (
    <div className="mx-auto flex w-full max-w-[360px] flex-col items-center gap-4 text-center text-text-base">
      <svg
        aria-hidden="true"
        viewBox="0 0 320 216"
        className="w-full max-w-[272px]"
        fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" strokeLinecap="round"
      >
        <g transform="translate(9 1)" className="[&>*]:[vector-effect:non-scaling-stroke]">
          <path d="M70 62 124 48 178 62 232 48V152L178 166 124 152 70 166Z" />
          <path d="M124 48 178 62V166L124 152Z" className="fill-[var(--theme-sidebar)]" />
          <circle cx="90" cy="142" r="4" fill="currentColor" stroke="none" />
          <motion.path
            d="M90 142C93 139 101 126 108 124S125 133 132 130 144 113 152 108 170 104 178 100 196 87 200 84"
            strokeDasharray="5 5"
            initial={false}
            animate={{ strokeDashoffset: busy && !reduced ? -10 : 0 }}
            transition={busy && !reduced ? { duration: 0.55, ease: "linear", repeat: Infinity } : { duration: 0 }}
          />
          <path d="M203 71 213 81M203 81 213 71" opacity={busy ? 0 : 1} />
        </g>
      </svg>
      <h3 className="text-[16px] font-medium leading-6" aria-live="polite">{title}</h3>
      <Button size="sm" className="min-w-28" disabled={busy} onClick={onAction}>{action}</Button>
    </div>
  );
}
