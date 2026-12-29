import { memo, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useComposerGarden } from "../../theme/ThemeProvider";
import { composerGardens, type ComposerGardenId } from "../../theme/themeTypes";
import { contextCapacity } from "../ContextCapacityIndicator";
import { shouldReduceMotion, subscribeInteractionPreferences } from "../settings/interactionPreferences";

type GardenProps = {
  theme: Exclude<ComposerGardenId, "off">;
  dark: boolean;
  ratio: number;
  thumbnail?: boolean;
  className?: string;
  onEmpty?: () => void;
};

export const GardenCanvas = memo(function GardenCanvas({
  theme,
  dark,
  ratio,
  thumbnail = false,
  className,
  onEmpty,
}: GardenProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const target = useRef(ratio);
  const reduced = useSyncExternalStore(subscribeInteractionPreferences, shouldReduceMotion, () => true);
  const refresh = useRef<() => void>(undefined);

  useEffect(() => {
    target.current = ratio;
    refresh.current?.();
  }, [ratio]);

  useEffect(() => {
    const canvas = ref.current!;
    let disposed = false;
    let cleanup: (() => void) | undefined;
    const quiet = thumbnail || reduced;
    // The artwork is loaded only when a garden or its picker is visible.
    void import("./gardenPainter.js").then(({ GardenPainter }) => {
      if (disposed || !canvas.getContext("2d")) return;
      const index = composerGardens.indexOf(theme);
      if (thumbnail) {
        // Render previews once. Do not retain six animation loops or their atlases.
        const dimensions = canvas.clientWidth < 80 ? [150, 66] : [184, 66];
        const still = new GardenPainter(canvas, index, dark, true);
        still.resize(dimensions[0], dimensions[1], 2);
        still.advance(100, 0, true);
        return;
      }
      const painter = new GardenPainter(canvas, index, dark, false);
      let frame = 0,
        last = 0,
        visible = false;
      function schedule() {
        if (!frame && visible && !document.hidden) frame = requestAnimationFrame(paint);
      }
      function paint(now: number) {
        frame = 0;
        if (!visible || document.hidden || !canvas.clientWidth || !canvas.clientHeight) return;
        const delta = last ? now - last : 16;
        if (!quiet && delta < 30 && !painter.stirring && canvas.dataset.phase === "idle") {
          schedule();
          return;
        }
        last = now;
        const phase = painter.advance(target.current * 100, Math.min(64, delta) / 1000, quiet);
        if (canvas.dataset.phase !== phase) canvas.dataset.phase = phase;
        if (target.current === 0 && phase === "idle") onEmpty?.();
        else if (!quiet) schedule();
      }
      function resize() {
        painter.resize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
        schedule();
      }
      function resume() {
        last = 0;
        if (document.hidden || !visible) {
          cancelAnimationFrame(frame);
          frame = 0;
          painter.release();
        } else schedule();
      }
      const size = new ResizeObserver(resize);
      const visibility = new IntersectionObserver(([entry]) => {
        visible = entry.isIntersecting;
        resume();
      });
      function move(e: PointerEvent) {
        const box = canvas.getBoundingClientRect();
        const scale = 78 / box.height;
        painter.touch((e.clientX - box.left) * scale - 18, (e.clientY - box.bottom) * scale + 1, e.timeStamp);
      }
      const release = () => painter.release();
      if (!quiet) {
        canvas.addEventListener("pointermove", move);
        canvas.addEventListener("pointerleave", release);
        canvas.addEventListener("pointercancel", release);
        canvas.addEventListener("pointerup", release);
      }
      document.addEventListener("visibilitychange", resume);
      refresh.current = schedule;
      resize();
      size.observe(canvas);
      visibility.observe(canvas);
      cleanup = () => {
        refresh.current = undefined;
        cancelAnimationFrame(frame);
        size.disconnect();
        visibility.disconnect();
        document.removeEventListener("visibilitychange", resume);
        canvas.removeEventListener("pointermove", move);
        canvas.removeEventListener("pointerleave", release);
        canvas.removeEventListener("pointercancel", release);
        canvas.removeEventListener("pointerup", release);
      };
    });
    return () => {
      disposed = true;
      cleanup?.();
    };
  }, [theme, dark, thumbnail, reduced, onEmpty]);

  return <canvas key={theme} ref={ref} className={className} aria-hidden="true" data-garden={theme} />;
});

export const ComposerGarden = memo(function ComposerGarden(props: Parameters<typeof contextCapacity>[0] & { preview?: boolean }) {
  const { garden, dark } = useComposerGarden();
  const ratio = garden === "off" ? 0 : props.preview && !props.snapshot ? 0.56 : contextCapacity(props).ratio;
  const [grown, setGrown] = useState(false);
  const clear = useCallback(() => setGrown(false), []);
  useEffect(() => {
    if (garden === "off") setGrown(false);
    else if (ratio > 0) setGrown(true);
  }, [garden, ratio]);
  if (garden === "off" || (!grown && ratio === 0)) return null;
  return (
    <GardenCanvas
      theme={garden}
      dark={dark}
      ratio={ratio}
      onEmpty={clear}
      className="mx-2 block h-12 w-[calc(100%-1rem)] touch-pan-y select-none"
    />
  );
});
