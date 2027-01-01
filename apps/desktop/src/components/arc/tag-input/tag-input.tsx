// Adapted from https://uiarc.dev/r/tag-input.json (MIT, see ../LICENSE).
// Controlled, selection-only variant. Tags are opened from the table list.
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { X } from "lucide-react";
import { useRef, type ReactNode } from "react";
import { motionTokens } from "../motion-tokens";
import styles from "./tag-input.module.css";

interface Props {
  label: string;
  value: string[];
  active?: string;
  displayName: (tag: string) => string;
  icon?: ReactNode;
  onPick: (tag: string) => void;
  onValueChange: (next: string[]) => void;
  removeLabel: (tag: string) => string;
}

export function TagInput({ label, value, active, displayName, icon, onPick, onValueChange, removeLabel }: Props) {
  const reduced = useReducedMotion();
  const root = useRef<HTMLDivElement>(null);
  function focus(tag: string | undefined) {
    const target = tag && root.current?.querySelector<HTMLButtonElement>(`[data-tag="${CSS.escape(tag)}"] button`);
    if (target) {
      target.focus({ preventScroll: true });
      target.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }
  function remove(tag: string) {
    const next = value.filter(item => item !== tag);
    focus(next[Math.min(value.indexOf(tag), next.length - 1)]);
    onValueChange(next);
  }
  return <div ref={root} role="group" aria-label={label} className={styles.content}>
    <AnimatePresence initial={false} mode="popLayout">{value.map((tag, index) =>
      <motion.span key={tag} data-tag={tag} data-picked={tag === active || undefined} className={styles.tag}
        layout={reduced ? false : "position"} initial={reduced ? false : { opacity: 0, scale: .9 }}
        animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: .9, transition: { duration: reduced ? 0 : .1 } }}
        transition={reduced ? { duration: 0 } : motionTokens.spring.morph}>
        <button type="button" aria-pressed={tag === active} onClick={() => onPick(tag)}
          onKeyDown={event => {
            if (event.key === "Backspace" || event.key === "Delete") { event.preventDefault(); remove(tag); }
            if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
              event.preventDefault();
              focus(value[(index + (event.key === "ArrowLeft" ? -1 : 1) + value.length) % value.length]);
            }
          }}>{icon}{displayName(tag)}</button>
        <button type="button" aria-label={removeLabel(tag)} onClick={() => remove(tag)}><X size={14} /></button>
      </motion.span>)}</AnimatePresence>
  </div>;
}
