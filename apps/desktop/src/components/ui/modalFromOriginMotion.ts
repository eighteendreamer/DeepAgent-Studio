import { animatePanel, panelTiming, prefersReducedMotion, type PanelPose } from "./springMotion";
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

export type ModalPose = PanelPose & { shade: number };

export function playDialog(
  backdrop: HTMLElement,
  panel: HTMLElement,
  origin: ModalTriggerOrigin | null,
  open: boolean,
  previous: ModalPose | null,
  onExit: () => void,
) {
  if (prefersReducedMotion()) {
    if (!open) onExit();
    return;
  }

  if (origin) {
    const box = panel.getBoundingClientRect();
    const x = Math.max(0, Math.min(box.width, origin.centerX - box.left));
    const y = Math.max(0, Math.min(box.height, origin.centerY - box.top));
    panel.style.transformOrigin = `${x}px ${y}px`;
  } else {
    panel.style.transformOrigin = "center";
  }

  const pose = previous && { opacity: previous.opacity, transform: previous.transform };
  const motion = animatePanel(panel, open, pose);
  const shade = backdrop.animate([{ opacity: previous?.shade ?? (open ? 0 : 1) }, { opacity: open ? 1 : 0 }],
    { ...panelTiming, fill: open ? "backwards" : "both" });
  if (!open) motion.onfinish = onExit;

  return () => {
    // Preserve the rendered frame across a rapid Escape → Enter reversal.
    const style = motion.playState === "running" ? getComputedStyle(panel) : null;
    const frame = style && { opacity: Number(style.opacity), transform: style.transform, shade: Number(getComputedStyle(backdrop).opacity) };
    motion.onfinish = null;
    motion.cancel();
    shade.cancel();
    return frame;
  };
}
