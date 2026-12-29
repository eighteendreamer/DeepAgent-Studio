import { cubicBezier } from "framer-motion";
import { prefersReducedMotion } from "./springMotion";

// Adapted from the supplied GenieMenu (@imharshin). The pull and the fold
// overlap on one timeline. Swapping the easing coordinates gives its inverse.
const enter = { duration: 470, easing: "cubic-bezier(.28,.04,.14,1)", elapsed: cubicBezier(.04, .28, 1, .14) };
const exit = { duration: 175, easing: "cubic-bezier(.42,0,.22,1)", elapsed: cubicBezier(0, .42, 1, .22) };
const clamp = (v: number) => Math.max(0, Math.min(1, v));
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
function smooth(a: number, b: number, p: number) {
  const t = clamp((p - a) / (b - a));
  return t * t * (3 - 2 * t);
}

function measure(node: HTMLElement, trigger: HTMLElement) {
  const rect = node.getBoundingClientRect();
  const button = trigger.getBoundingClientRect();
  const side = node.dataset.side || (rect.bottom <= button.top ? "top" : "bottom");
  const horizontal = side === "left" || side === "right";
  const sign = side === "top" || side === "left" ? -1 : 1;
  // An icon's painted area is smaller than its hit target. For a conversation
  // title use the trailing dots, and for a picker use the whole control.
  const icon = trigger.querySelector(".session-menu-icon")?.getBoundingClientRect();
  const source = icon ?? button;
  const feedback = trigger.matches(".ui-icon-button") ? getComputedStyle(trigger, "::before") : null;
  const sourceWidth = icon ? button.height : parseFloat(feedback?.width ?? "") || button.width;
  const sourceHeight = parseFloat(feedback?.height ?? "") || button.height;
  const x = source.left + source.width / 2, y = source.top + source.height / 2;
  const width = horizontal ? rect.height : rect.width;
  const length = horizontal ? rect.width : rect.height;
  const span = horizontal ? sourceHeight : sourceWidth;
  const edge = (horizontal ? sourceWidth : sourceHeight) / 2;
  const across = horizontal ? y - rect.top : x - rect.left;
  const gap = horizontal ? (sign > 0 ? rect.left - x : x - rect.right)
    : (sign > 0 ? rect.top - y : y - rect.bottom);
  // The reference uses a 48px control and a 248 × 218 card. A smaller Studio
  // icon should narrow the neck, without shrinking the whole pull with it.
  const unit = Math.min(1, Math.max(edge / 24, Math.min(width / 248, length / 218)));
  const drift = (1 - 2 * clamp(across / width)) * 15 * unit;
  const head = Math.min(width * .65, Math.max(70 * unit, span * .78));
  const style = getComputedStyle(node);
  return { horizontal, sign, x, y, width, length, span, edge, across, gap, unit, drift, head,
    sourceRadius: parseFloat((feedback ?? getComputedStyle(trigger)).borderTopLeftRadius),
    color: style.backgroundColor, radius: parseFloat(style.borderTopLeftRadius), shadow: style.boxShadow,
    liftShadow: style.getPropertyValue("--ui-menu-lift").trim() !== "none" };
}

type Geometry = ReturnType<typeof measure>;

function cardFrames(g: Geometry, open: boolean) {
  const { horizontal, sign, width, length, unit, gap } = g;
  // Hinge on the far edge. As it swings towards the viewer, the near edge
  // dips away from the control and then comes back to its settled position.
  const inset = Math.min(34, width * .14);
  const origin = Math.max(inset, Math.min(width - inset, g.across));
  const far = sign > 0 ? "100%" : "0%";
  const transformOrigin = horizontal ? `${far} ${origin}px` : `${origin}px ${far}`;
  const perspective = Math.max(620, length * 2.6, width * 1.25);
  const startHeight = Math.min(length * .5, Math.max(100 * unit, g.head * .72));
  // One-line usage hints need a shorter throw than a full menu.
  const reach = Math.min(64 * unit, gap + length * .22);
  const bounce = Math.min(24, length * .2);
  const depth = 1 + (startHeight * Math.sin(48 * Math.PI / 180) + 95) / perspective;
  const startX = (g.across + g.drift - origin) * depth + (origin - width / 2) * g.head / width;
  return Array.from({ length: 61 }, (_, i) => {
    const p = i / 60;
    const k = clamp((p - .22) / .78);
    const cubic = (1 - k) ** 3;
    const quart = cubic * (1 - k);
    const wave = Math.sin(Math.PI * k);
    const angle = sign * 48 * (1 - smooth(.05, .96, k) ** .92);
    const z = -95 * cubic + 16 * wave * smooth(.2, .7, k);
    const cushion = 4.5 * Math.sin(Math.PI * clamp((k - .25) / .75)) * (1 - k * .35);
    const x = startX * cubic;
    const sx = mix(1, g.head / width, quart);
    const sy = mix(1, startHeight / length, cubic);
    // Solve for the projected edge that meets the neck. A fixed translation
    // like the original's -146px leaves a gap on tall or upward-facing menus.
    const tilt = Math.abs(angle) * Math.PI / 180;
    const near = mix(reach, gap, smooth(.04, .78, k)) + bounce * Math.sin(Math.PI * clamp(k / .64));
    const projection = 1 + (length * sy * Math.sin(tilt) - z) / perspective;
    const travel = (near - length - gap) * projection + length * sy * Math.cos(tilt);
    const y = sign * (travel * (1 - smooth(.42, .73, k)) + cushion);
    const pose = horizontal
      ? `translate3d(${y}px,${x}px,${z}px) rotateY(${-angle}deg) scale(${sy},${sx})`
      : `translate3d(${x}px,${y}px,${z}px) rotateX(${angle}deg) scale(${sx},${sy})`;
    const lift = `0 ${wave * 12}px ${wave * 32}px rgb(0 0 0 / ${wave * .09})`;
    return {
      transformOrigin, transform: `perspective(${perspective}px) ${pose}`,
      borderRadius: `${g.radius + 10 * (1 - smooth(0, .6, k))}px`,
      ...(g.liftShadow && { boxShadow: g.shadow === "none" ? lift : `${g.shadow}, ${lift}` }),
      // The live labels share the card's opacity. No separate blur or delay.
      opacity: smooth(.22, .31, p),
      pointerEvents: open && p > .78 ? "auto" : "none",
    };
  });
}

let filterId = 0;
// The trigger is a stationary anchor. Only the bridge and popup change shape.
function createPull(g: Geometry) {
  const svg = (tag: string, attrs: Record<string, string | number> = {}) => {
    const element = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [key, value] of Object.entries(attrs)) element.setAttribute(key, String(value));
    return element;
  };
  const { sign, horizontal, span, edge, unit } = g;
  const layer = svg("svg", { class: "liquid-menu-pull", "aria-hidden": "true" });
  const filter = svg("filter", { id: `liquid-pull-${++filterId}`, x: "-50%", y: "-50%", width: "200%", height: "200%", "color-interpolation-filters": "sRGB" });
  const blur = svg("feGaussianBlur");
  filter.append(blur, svg("feColorMatrix", { values: "1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 24 -10" }));
  const group = svg("g", { filter: `url(#${filter.id})` });
  const drop = svg("path");
  // Merge against the control's rounded rectangle and feather the seam at
  // its edge. This leaves the native glyph and the hit target untouched.
  group.append(svg("rect", { x: -span / 2, y: -edge, width: span, height: 2 * edge, rx: g.sourceRadius }), drop);
  layer.append(filter, group);
  const half = Math.ceil(Math.max(span, g.head) / 2 + 32);
  const axis = horizontal ? `matrix(0,1,${sign},0,0,0)` : `scaleY(${sign})`;
  layer.setAttribute("viewBox", `${-half} -32 ${2 * half} 180`);
  Object.assign(layer.style, {
    left: `${g.x - half}px`, top: `${g.y - 32}px`, width: `${2 * half}px`, height: "180px",
    transformOrigin: `${half}px 32px`, transform: axis,
    maskImage: `linear-gradient(transparent ${26 + edge}px, black ${33 + edge}px)`,
  });
  document.body.append(layer);
  return {
    remove() {
      layer.remove();
    },
    draw(p: number) {
      const d = clamp(p / .34);
      const pull = mix(d < .5 ? 4 * d ** 3 : 1 - 4 * (1 - d) ** 3, d, .46);
      // Start in the button's tint and release into the elevated menu color.
      group.style.fill = `color-mix(in srgb, ${g.color}, var(--theme-fg, currentColor) ${7 * (1 - smooth(.3, .94, d))}%)`;
      const top = mix(-2, 40, smooth(.12, .95, d)) * edge / 24;
      const bottom = mix(edge, Math.min(110 * unit, g.gap + g.length * .7), pull);
      const cx = g.drift * pull;
      const foot = mix(span * .32, g.head / 2, pull);
      const neck = foot * mix(.87, .52, smooth(.25, .76, d));
      const r = Math.min(22 * unit, neck * .8, (bottom - top) * .48);
      const a = cx - neck, b = cx + neck, l = cx - foot, h = cx + foot;
      drop.setAttribute("d", `M${a+r} ${top} H${b-r} Q${b} ${top} ${b} ${top+r}
        L${h} ${bottom-r} Q${h} ${bottom} ${h-r} ${bottom} H${l+r}
        Q${l} ${bottom} ${l} ${bottom-r} L${a} ${top+r} Q${a} ${top} ${a+r} ${top} Z`);
      blur.setAttribute("stdDeviation", String(7.8 * unit * Math.sin(Math.PI * clamp(d / .88))));
      layer.style.opacity = String(smooth(0, .055, p) * (1 - smooth(.225, .305, p)));
    },
  };
}

export function createLiquidMenuReveal(node: HTMLElement, anchor: { current: HTMLElement | null }) {
  let frame = 0;
  let animation: Animation | undefined;
  let geometry: Geometry | undefined;
  let pull: ReturnType<typeof createPull> | undefined;
  let opening = false;
  let lastTime = 0;

  function progress() {
    const t = animation?.effect?.getComputedTiming().progress ?? 0;
    return opening ? t : 1 - t;
  }

  function stop() {
    cancelAnimationFrame(frame);
    if (animation) {
      animation.onfinish = null;
      animation.cancel();
      animation = undefined;
    }
    pull?.remove();
    pull = undefined;
    geometry = undefined;
    delete node.dataset.liquidMotion;
  }

  function drawPull() {
    if (!animation) return;
    // A cold first paint can skip the entire neck. Limit the step only while
    // joining the two surfaces, then leave the rest to the compositor.
    const time = Number(animation.currentTime);
    if (opening && animation.playState === "running" && time - lastTime > 1000 / 30) {
      animation.currentTime = lastTime + 1000 / 30;
    }
    lastTime = Number(animation.currentTime);
    const p = progress();
    if (geometry && anchor.current && p > .004 && p < .315) {
      pull ??= createPull(geometry);
      pull.draw(p);
    } else if (pull) {
      pull.remove();
      pull = undefined;
    }
    if (!opening || p < .315) frame = requestAnimationFrame(drawPull);
  }

  function play(open: boolean, finish: () => void) {
    const start = node.dataset.liquidMotion ? progress() : Number(!open);
    const previous = geometry;
    stop();
    if (prefersReducedMotion() || start === Number(open)) {
      if (!open) finish();
      return;
    }
    opening = open;
    node.dataset.liquidMotion = open ? "opening" : "closing";
    const begin = () => {
      const trigger = anchor.current;
      if (!trigger?.isConnected || !trigger.offsetWidth || !node.offsetWidth || !node.offsetHeight) {
        stop();
        if (!open) finish();
        return;
      }
      geometry = previous ?? measure(node, trigger);
      const poses = cardFrames(geometry, open);
      const { duration, easing, elapsed } = open ? enter : exit;
      animation = node.animate(open ? poses : poses.reverse(), { duration, easing, fill: "both" });
      lastTime = duration * elapsed(open ? start : 1 - start);
      animation.currentTime = lastTime;
      animation.onfinish = () => {
        stop();
        if (!open) finish();
      };
      drawPull();
    };
    // Let the parent and Radix finish measuring and resolving collisions first.
    if (open && !previous) frame = requestAnimationFrame(begin);
    else begin();
  }
  return { play, stop };
}
