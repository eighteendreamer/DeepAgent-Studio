import { createEffortField } from "./effortField";
import { springEase } from "./springMotion";
import { shouldReduceMotion, subscribeInteractionPreferences } from "../settings/interactionPreferences";

// Only a short release gets a small rebound. A longer jump must not cross a stop twice.
const snap = { ms: 240, ease: springEase(1600, 58, 0.24) };
const travel = { ms: 220, ease: (t: number) => 1 - (1 - t) ** 4 };

export function createEffortMotion(root: HTMLElement, canvas: HTMLCanvasElement, initialRatio: number) {
  let ratio = initialRatio;
  let target = ratio;
  let from = ratio;
  let curve = snap;
  let started = 0;
  let frame = 0;
  let lastDraw = 0;
  let reduced: boolean;
  const field = createEffortField(canvas, () => ratio);

  function position(next: number) {
    ratio = next;
    root.style.setProperty("--effort-ratio", String(ratio));
    lastDraw = 0;
  }
  function tick(now: number) {
    if (ratio !== target) {
      const progress = Math.min(1, Math.max(0, now - started) / curve.ms);
      const next = from + (target - from) * curve.ease(progress);
      position(progress === 1 ? target : Math.min(1, Math.max(0, next)));
    }
    // Idle particles don't need the full refresh rate of a high-Hz display.
    if (!lastDraw || now - lastDraw >= 1000 / 24) {
      field.draw(now / 1000);
      lastDraw = now;
    }
    frame = requestAnimationFrame(tick);
  }
  function syncMotion() {
    reduced = shouldReduceMotion();
    cancelAnimationFrame(frame);
    position(target);
    field.draw(performance.now() / 1000, true);
    if (!reduced) frame = requestAnimationFrame(tick);
  }
  const unsubscribe = subscribeInteractionPreferences(syncMotion);
  syncMotion();

  return {
    getRatio: () => ratio,
    moveTo(next: number, dragging: boolean) {
      if (reduced || dragging) {
        target = next;
        position(next);
        if (reduced) field.draw(performance.now() / 1000, true);
      } else if (next !== target) {
        from = ratio;
        target = next;
        curve = target === 0 || target === 1 || Math.abs(target - from) > 0.21 ? travel : snap;
        started = performance.now();
      }
    },
    dispose() {
      unsubscribe();
      cancelAnimationFrame(frame);
      field.dispose();
    },
  };
}
