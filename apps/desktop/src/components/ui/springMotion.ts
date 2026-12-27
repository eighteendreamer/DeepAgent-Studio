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
export type PopupReveal = "menu" | "session" | "notification" | "todos";

const menuDuration = 305;

function closedPose(node: HTMLElement, trigger: HTMLElement | null, todos: boolean) {
  // The positioning wrapper stays fixed even when a running animation reverses.
  const { side } = node.dataset;
  const lateral = side === "left" || side === "right";
  const above = side === "top";
  const { left } = (node.parentElement ?? node).getBoundingClientRect();
  const rect = trigger?.getBoundingClientRect();
  const width = node.offsetWidth;
  const center = rect ? Math.max(12, Math.min(width - 12, rect.left + rect.width / 2 - left)) : width / 2;
  const x = lateral ? (side === "right" ? 0 : width) : center;
  const y = above ? node.offsetHeight : lateral ? 18 : 0;
  node.style.transformOrigin = `${x}px ${y}px`;

  // The 85% preset shortens the travel and keeps the opposite edge near its final size.
  const shift = above || side === "left" ? 8.1 : -8.1;
  const transform = todos ? "translateY(14.35px) scale(.985)"
    : lateral ? `translateX(${shift}px) scale(.86575,.95025)`
    : `translateY(${shift}px) scale(.95025,.86575)`;
  return { transform, opacity: 0 };
}

export function createPopupReveal(node: HTMLElement, kind: PopupReveal, getTrigger: () => HTMLElement | null) {
  let frame: number | undefined;
  let shell: Animation | undefined;
  let group: Animation | undefined;
  const stop = () => {
    if (frame !== undefined) cancelAnimationFrame(frame);
    frame = undefined;
    if (shell) shell.onfinish = null;
    shell?.cancel();
    group?.cancel();
    shell = group = undefined;
  };

  const play = (open: boolean, finish: () => void) => {
    // Dismissals before layout have no visible frame to animate away.
    if (prefersReducedMotion() || (!open && frame !== undefined)) {
      stop();
      if (!open) finish();
      return;
    }
    const list = kind === "todos" ? node.querySelector('[data-slot="item-group"]') : null;
    const live = shell?.playState === "running" ? getComputedStyle(node) : null;
    const pose = live && { opacity: Number(live.opacity), transform: live.transform };
    const listPose = list && live ? getComputedStyle(list).transform : null;
    stop();

    const run = () => {
      const closed = closedPose(node, getTrigger(), kind === "todos");
      const rest = { transform: "translateY(0) scale(1,1)", opacity: 1 };
      const remaining = pose ? Math.max(.35, open ? 1 - pose.opacity : pose.opacity) : 1;
      const timing: KeyframeAnimationOptions = {
        duration: menuDuration * (open ? 1 : .62) * remaining,
        easing: softEase,
        fill: open ? "backwards" : "both",
      };
      const frames: Keyframe[] = [pose ?? (open ? closed : rest)];
      if (open && !pose) {
        frames.push({ transform: "translateY(0) scale(.9949,.9898)", opacity: 1, offset: .58 });
      }
      frames.push(open ? rest : closed);
      shell = node.animate(frames, timing);
      if (list) {
        const start = "translateY(19.75px)", end = "translateY(0)";
        group = list.animate([{ transform: listPose ?? (open ? start : end) }, { transform: open ? end : start }], timing);
      }
      if (!open) shell.onfinish = finish;
    };

    if (open && !pose) {
      // Radix and Base UI choose the final side during placement.
      const pending = node.animate([{ opacity: 0 }, { opacity: 0 }], { duration: 1, fill: "both" });
      shell = pending;
      frame = requestAnimationFrame(() => {
        frame = undefined;
        pending.cancel();
        run();
      });
    } else run();
  };
  return { play, stop };
}
