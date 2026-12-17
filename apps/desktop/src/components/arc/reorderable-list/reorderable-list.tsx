// Adapted from https://uiarc.dev/r/reorderable-list.json (MIT, see ../LICENSE).
import { useEffect, useRef, useState, type ReactNode } from "react";
import { AnimatePresence, motion, Reorder, useDragControls, useMotionValue, useReducedMotion, type Variants } from "framer-motion";
import { GripVertical } from "lucide-react";
import { Button } from "../../shadcn/button";
import { motionTokens } from "../motion-tokens";
import styles from "./reorderable-list.module.css";

const settle = { bounceStiffness: 520, bounceDamping: 40 };
const roll: Variants = {
  enter: (direction: number) => ({ opacity: 0, y: `${.5 * direction}em`, filter: `blur(${motionTokens.blur.subtle}px)` }),
  center: { opacity: 1, y: 0, filter: "blur(0px)" },
  exit: (direction: number) => ({ opacity: 0, y: `${-.5 * direction}em`, filter: `blur(${motionTokens.blur.subtle}px)`,
    transition: { duration: motionTokens.duration.instant, ease: [...motionTokens.ease.standard] } }),
};

interface Props<T extends string> {
  values: T[];
  label: string;
  helpId: string;
  handleLabel: (value: T) => string;
  onMove: (source: T, target: T) => void;
  children: ReactNode[];
  rowAttributes?: (value: T) => Record<`data-${string}`, string>;
}

export function ReorderableList<T extends string>({ values, label, helpId, handleLabel, onMove, children, rowAttributes }: Props<T>) {
  const [preview, setPreview] = useState<T[]>();
  const [moved, setMoved] = useState<{ id: T }>();
  const [pressed, setPressed] = useState<T>();
  const handles = useRef(new Map<T, HTMLButtonElement>());
  const list = useRef<HTMLUListElement>(null);
  const drag = useRef<{ stop: () => void } | undefined>(undefined);
  useEffect(() => () => drag.current?.stop(), []);
  useEffect(() => {
    if (!moved) return;
    handles.current.get(moved.id)?.focus({ preventScroll: true });
    const timer = window.setTimeout(() => setMoved(undefined), 260);
    return () => window.clearTimeout(timer);
  }, [moved]);

  // Motion reorders live. Publish a single move only on a valid drop so an
  // interrupted gesture never writes intermediate priorities to settings.
  function start(id: T, pointerId: number) {
    const container = list.current;
    if (drag.current || !container) return false;
    setMoved(undefined);
    setPressed(id);
    // Snapshot untransformed slots. A short touch can end before Motion's
    // first frame, or cross several positions in one frame.
    const slots = Array.from(container.children, child => {
      const row = child as HTMLElement;
      return row.offsetTop + row.offsetHeight / 2;
    });
    const stop = () => {
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      window.removeEventListener("blur", cancel);
      drag.current = undefined;
    };
    const cancel = () => { stop(); setPreview(undefined); setPressed(undefined); };
    const finish = (event: PointerEvent) => {
      if (event.pointerId !== pointerId) return;
      const bounds = container.getBoundingClientRect();
      cancel();
      if (event.type !== "pointerup" ||
        event.clientX < bounds.left || event.clientX > bounds.right ||
        event.clientY < bounds.top || event.clientY > bounds.bottom) return;
      const y = event.clientY - bounds.top;
      const target = values[slots.reduce((best, center, i) => Math.abs(center - y) < Math.abs(slots[best] - y) ? i : best, 0)];
      if (target && target !== id) onMove(id, target);
    };
    drag.current = { stop };
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
    window.addEventListener("blur", cancel);
    return true;
  }

  return <Reorder.Group ref={list} axis="y" values={preview ?? values} aria-label={label} className={styles.list}
    onReorder={(next: T[]) => {
      if (!drag.current || next.length !== values.length) return;
      setPreview(next);
    }}>
    {(preview ?? values).map((id, index) => <Row key={id} value={id} index={index} lifted={moved?.id === id || pressed === id}
      attributes={rowAttributes?.(id)} handleLabel={handleLabel(id)} helpId={helpId}
      handleRef={el => { if (el) handles.current.set(id, el); else handles.current.delete(id); }}
      start={pointerId => start(id, pointerId)}
      move={step => {
        const target = values[index + step];
        if (drag.current || !target) return;
        setMoved({ id });
        onMove(id, target);
      }}>
      {children[values.indexOf(id)]}
    </Row>)}
  </Reorder.Group>;
}

function Row({ value, index, lifted, attributes, handleLabel, helpId, handleRef, start, move, children }: {
  value: string; index: number; lifted: boolean; attributes?: Record<string, string>;
  handleLabel: string; helpId: string; handleRef: (el: HTMLButtonElement | null) => void;
  start: (pointerId: number) => boolean; move: (step: -1 | 1) => void; children: ReactNode;
}) {
  const controls = useDragControls();
  const reduced = useReducedMotion();
  const y = useMotionValue(0);
  const [previous, setPrevious] = useState(index);
  const [direction, setDirection] = useState(1);
  if (previous !== index) {
    setDirection(index > previous ? 1 : -1);
    setPrevious(index);
  }
  return <Reorder.Item {...attributes} value={value} dragControls={controls} dragListener={false}
    dragMomentum={false} dragTransition={settle} className={styles.row} data-lifted={lifted || undefined}
    onDragEnd={() => { if (reduced) y.jump(0); }}
    style={{ y }} animate={{ scale: lifted && !reduced ? 1.02 : 1 }}
    transition={reduced ? { duration: 0 } : { ...motionTokens.spring.smooth, scale: motionTokens.spring.snappy }}>
    <Button ref={handleRef} variant="ghost" size="icon" draggable={false}
      aria-label={handleLabel} aria-describedby={helpId} className={styles.handle}
      onPointerDown={event => {
        if (!event.isPrimary || event.button !== 0 || !start(event.pointerId)) return;
        controls.start(event);
      }}
      onKeyDown={event => {
        if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
        event.preventDefault();
        move(event.key === "ArrowUp" ? -1 : 1);
      }}>
      <GripVertical size={16} aria-hidden="true"/>
    </Button>
    {children}
    <span className={styles.position} aria-hidden="true">
      <AnimatePresence initial={false} mode="popLayout" custom={direction}>
        <motion.span key={reduced ? "static" : index} custom={direction} variants={roll}
          initial={reduced ? false : "enter"} animate="center" exit={reduced ? undefined : "exit"}
          transition={{ duration: reduced ? 0 : motionTokens.duration.standard, ease: [...motionTokens.ease.enter] }}>
          {String(index + 1).padStart(2, "0")}
        </motion.span>
      </AnimatePresence>
    </span>
  </Reorder.Item>;
}
