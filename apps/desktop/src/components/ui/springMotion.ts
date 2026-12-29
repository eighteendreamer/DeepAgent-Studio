import { shouldReduceMotion as prefersReducedMotion } from "../settings/interactionPreferences";

// One motion source for the reference demo and the production UI.
export const SHARE_MOTION = {
  open: {
    width: { stiffness: 306.25, damping: 28, duration: 0.7, delay: 0 },
    height: { stiffness: 196, damping: 18.34, duration: 0.86, delay: 0.057 },
  },
  close: {
    width: { stiffness: 400, damping: 33, duration: 0.64, delay: 0.07 },
    height: { stiffness: 600.25, damping: 40, duration: 0.62, delay: 0 },
  },
  resize: { stiffness: 280, damping: 24, duration: 0.64 },
} as const;

export function springEase(stiffness: number, damping: number, duration: number) {
  const decay = damping / 2;
  const frequency = Math.sqrt(stiffness - decay * decay);
  return (progress: number) => {
    if (progress === 0 || progress === 1) return progress;
    const time = progress * duration;
    return 1 - Math.exp(-decay * time) *
      (Math.cos(frequency * time) + decay / frequency * Math.sin(frequency * time));
  };
}

export { prefersReducedMotion };
export { INTERACTION_PREFERENCES_CHANGED } from "../settings/interactionPreferences";

/** GSAP's color parser expects RGB/HSL; themes may resolve to OKLab/color(). */
export function motionColor(color: string): string {
  if (/^rgba?\(/i.test(color)) return color;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d");
  if (!context) return color;
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
  return `rgba(${red}, ${green}, ${blue}, ${alpha / 255})`;
}

export const SOFT_SPRING = { stiffness: 360, damping: 34, duration: 0.42 } as const;

export const popupEase = "cubic-bezier(.25,.5,.25,1)";
export const softEase = "cubic-bezier(.378,.66,.21,1)";
export type PopupReveal = "menu" | "session" | "notification" | "liquid" | "icon-menu";

// Base UI Menu preset shared by menus, nested panels and dialogs.
export const panelTiming = { duration: 100, easing: "ease-out" } as const;
const closed = { opacity: 0, transform: "scale(0.98)" };
const rest = { opacity: 1, transform: "scale(1)" };
export type PanelPose = { opacity: number; transform: string };

export function animatePanel(node: HTMLElement, open: boolean, previous?: PanelPose | null) {
  return node.animate([previous ?? (open ? closed : rest), open ? rest : closed], {
    ...panelTiming, fill: open ? "backwards" : "both",
  });
}

export function createPopupReveal(node: HTMLElement) {
  let animation: Animation | undefined;
  const stop = () => {
    if (!animation) return;
    animation.onfinish = null;
    animation.cancel();
    animation = undefined;
  };

  const play = (open: boolean, finish: () => void) => {
    if (prefersReducedMotion()) {
      stop();
      if (!open) finish();
      return;
    }
    // Read both values before cancel so rapid reopen starts at the visible frame.
    const live = animation?.playState === "running" ? getComputedStyle(node) : null;
    const previous = live && { opacity: Number(live.opacity), transform: live.transform };
    stop();
    animation = animatePanel(node, open, previous);
    if (!open) animation.onfinish = finish;
  };
  return { play, stop };
}
