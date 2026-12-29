import gsap from "gsap";
import { cubicBezier } from "framer-motion";
import { clamp, messagePath, messageSpring, mix } from "./messageMotion";
import { prefersReducedMotion } from "./springMotion";

export type SendBox = { x: number; y: number; width: number; height: number };
export type SendFlight = { finish: () => void; cancel: () => void };
type Appearance = { fontSize: number; lineHeight: number; radii: number[]; background: string };

const gather = cubicBezier(0, 0, .58, 1);
const compression = cubicBezier(.4, 0, .2, 1);
const rebound = messageSpring(.455, .55, .718);

export function playMessageSendFlight({
  carrier, composer, start, getEnd, appearance, boundsWidth = window.innerWidth, onFinish,
}: {
  carrier: HTMLElement;
  composer: HTMLElement;
  start: SendBox;
  getEnd: () => SendBox | null;
  appearance: { end: Appearance };
  boundsWidth?: number;
  onFinish: () => void;
}): SendFlight & { timeline: gsap.core.Timeline } {
  const destination = getEnd();
  let finished = false;
  const finish = () => {
    if (finished) return;
    finished = true;
    timeline.kill();
    onFinish();
  };
  const timeline = gsap.timeline({ onComplete: finish });
  const flight = { timeline, finish: () => { timeline.progress(1); finish(); }, cancel: finish };
  if (!destination || prefersReducedMotion()) {
    finish();
    return flight;
  }

  const end = destination;
  const { fontSize, lineHeight, radii, background } = appearance.end;
  const emerge = end.height > start.height + 10;
  const startWidth = !emerge && end.height < 2 * lineHeight + 18 ? Math.max(start.width, end.width) : end.width;
  const startX = Math.max(0, Math.min(start.x, boundsWidth - end.width - 3));
  const path = messagePath(end.x - startX, end.y - start.y);
  const duration = emerge ? path.duration : 900;
  const flash = document.documentElement.classList.contains("dark") ? .35 : .7;
  const toolbar = composer.querySelector(".composer-toolbar")?.getBoundingClientRect().top;
  const radius = radii.map(value => value + "px").join(" ");

  // Keep line breaks and chips fixed as the outer surface gathers.
  const content = document.createElement("div");
  content.append(...Array.from(carrier.childNodes));
  Object.assign(content.style, {
    width: end.width + "px", boxSizing: "border-box", padding: carrier.style.padding,
    fontSize: fontSize + "px", lineHeight: lineHeight + "px",
  });
  carrier.append(content);
  Object.assign(carrier.style, {
    padding: "0px", height: end.height + "px", borderRadius: radius,
    transformOrigin: `${end.width / 2}px ${end.height / 2}px`,
  });

  const clock = { ms: 0 };
  let lastPaint = 0;
  const paint = () => {
    const live = getEnd();
    if (!live || prefersReducedMotion()) { finish(); return; }
    // Loading a new transcript can block the first GSAP tick. Preserve the
    // launch instead of skipping directly to the middle of the curve.
    if (lastPaint < path.duration && clock.ms - lastPaint > 1000 / 30 && clock.ms < duration) {
      timeline.time((lastPaint + 1000 / 30) / 1000, true);
    }
    const { ms } = clock;
    lastPaint = ms;
    const offset = path.at(ms);
    // The timeline may scroll or collapse an editor while the message is in flight.
    const x = startX + offset.x + (live.x - end.x) * offset.progress;
    const y = start.y + offset.y + (live.y - end.y) * offset.progress;
    const amount = ms < 182 ? compression(ms / 182) : 1 - rebound(clamp((ms - 182) / 718));
    const scale = emerge ? 1 : 1 - .20 * Math.min(1, 48 / end.height) * amount;
    const wash = emerge ? 0 : flash * (1 - compression(clamp(ms / 585)));
    const crop = toolbar == null ? 0 : Math.max(0, y + end.height - toolbar + 2) * (1 - offset.progress);
    Object.assign(carrier.style, {
      transform: `translate3d(${x}px,${y}px,0) scale(${scale})`,
      width: mix(startWidth, end.width, gather(clamp(ms / 130))) + "px",
      backgroundColor: wash ? `color-mix(in srgb, white ${wash * 100}%, ${background})` : background,
      clipPath: crop ? `inset(0 0 ${crop}px 0 round ${radius})` : "none",
    });
  };
  paint();
  if (!finished) timeline.to(clock, { ms: duration, duration: duration / 1000, ease: "none", onUpdate: paint });
  return flight;
}
