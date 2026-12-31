import { useLayoutEffect, useRef, useState, type HTMLAttributes, type ReactNode } from "react";
import { motion } from "framer-motion";

interface AnimatedFileTreeProps extends HTMLAttributes<HTMLDivElement> {
  children: ReactNode;
}

/** A small, data-preserving tree shell inspired by the Animated File Tree interaction. */
export function AnimatedFileTree({ children, className, ...props }: AnimatedFileTreeProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [offsets, setOffsets] = useState<number[]>([]);
  const [activeOffset, setActiveOffset] = useState<number | null>(null);

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const update = () => {
      const nodes = Array.from(container.querySelectorAll<HTMLElement>("[data-tree-node='true']"));
      const next = nodes.map((node) => node.offsetTop + node.offsetHeight / 2);
      setOffsets(next);
      const active = nodes.find((node) => node.dataset.treeActive === "true");
      setActiveOffset(active ? active.offsetTop + active.offsetHeight / 2 : null);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(container);
    return () => observer.disconnect();
  }, [children]);

  const height = offsets.length ? offsets[offsets.length - 1] + 8 : 0;
  return (
    <div ref={containerRef} className={`sidebar-animated-file-tree ${className ?? ""}`} {...props}>
      {offsets.length > 0 && (
        <svg aria-hidden="true" className="sidebar-animated-file-tree-lines" width="13" height={height} viewBox={`0 0 13 ${height}`}>
          {offsets.map((offset, index) => (
            <path key={index} d={`M1 0 V${Math.max(0, offset - 6)} Q1 ${offset} 6 ${offset} H12`} />
          ))}
          {activeOffset !== null && (
            <motion.path
              d={`M1 0 V${Math.max(0, activeOffset - 6)} Q1 ${activeOffset} 6 ${activeOffset} H12`}
              className="sidebar-animated-file-tree-active-line"
              initial={false}
              animate={{ d: `M1 0 V${Math.max(0, activeOffset - 6)} Q1 ${activeOffset} 6 ${activeOffset} H12` }}
              transition={{ type: "spring", stiffness: 450, damping: 35 }}
            />
          )}
        </svg>
      )}
      {children}
    </div>
  );
}
