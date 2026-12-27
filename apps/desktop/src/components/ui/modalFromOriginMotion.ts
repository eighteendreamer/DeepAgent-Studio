import gsap from "gsap";
import { prefersReducedMotion, softEase } from "./springMotion";
export { prefersReducedMotion } from "./springMotion";

export interface ModalTriggerOrigin {
  centerX: number;
  centerY: number;
}

export function modalOriginFromElement(element: HTMLElement): ModalTriggerOrigin {
  const rect = element.getBoundingClientRect();
  return {
    centerX: rect.left + rect.width / 2,
    centerY: rect.top + rect.height / 2,
  };
}

export function playModalOriginOpen(
  backdrop: HTMLElement,
  panel: HTMLElement,
  _origin: ModalTriggerOrigin | null,
): gsap.core.Timeline {
  const timeline = gsap.timeline();
  if (prefersReducedMotion()) return timeline;
  return timeline.from([backdrop, panel], { opacity: 0, duration: 0.12, ease: "power1.out", clearProps: "opacity" });
}

export type ModalPose = { opacity: number; transform: string; shade: number };

export function playAnchoredDialog(
  backdrop: HTMLElement,
  panel: HTMLElement,
  trigger: HTMLElement,
  open: boolean,
  previous: ModalPose | null,
  onExit: () => void,
) {
  if (prefersReducedMotion()) {
    if (!open) onExit();
    return;
  }

  const { centerX, centerY } = modalOriginFromElement(trigger);
  const box = panel.getBoundingClientRect();
  const x = Math.max(0, Math.min(box.width, centerX - box.left));
  const y = Math.max(0, Math.min(box.height, centerY - box.top));
  panel.style.transformOrigin = `${x}px ${y}px`;

  const duration = 280;
  const rest = { opacity: 1, transform: "scale(1)" };
  const initial = previous ? { opacity: previous.opacity, transform: previous.transform }
    : open ? { opacity: 0, transform: "scale(.9226,.8986)" } : rest;
  const frames = open
    ? [initial, { opacity: 1, transform: "scale(.997,.994)", offset: .48 }, rest]
    : [initial, { opacity: 0, transform: "scale(.9346)" }];
  const ms = open ? duration : duration * .64 * Math.max(.4, initial.opacity);
  const timing: KeyframeAnimationOptions = { easing: softEase, duration: ms, fill: open ? "backwards" : "both" };
  const motion = panel.animate(frames, timing);
  const shade = backdrop.animate([{ opacity: previous?.shade ?? initial.opacity }, { opacity: open ? 1 : 0 }],
    { ...timing, duration: open ? ms * .68 : ms });
  if (!open) motion.onfinish = onExit;

  return () => {
    // Preserve the rendered frame across a rapid Escape → Enter reversal.
    const style = motion.playState === "running" ? getComputedStyle(panel) : null;
    const pose = style && { opacity: Number(style.opacity), transform: style.transform, shade: Number(getComputedStyle(backdrop).opacity) };
    motion.onfinish = null;
    motion.cancel();
    shade.cancel();
    return pose;
  };
}
