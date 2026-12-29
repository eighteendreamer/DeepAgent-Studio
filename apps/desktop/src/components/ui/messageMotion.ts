import { cubicBezier } from "framer-motion";
import { springEase } from "./springMotion";

export const messageEase = cubicBezier(.34, .04, .16, 1);
export const editDuration = { open: .47, close: .175 };
export const mix = (a: number, b: number, p: number) => a + (b - a) * p;
export const clamp = (p: number) => Math.max(0, Math.min(1, p));
export function smoothStep(p: number) {
  const t = clamp(p);
  return t * t * (3 - 2 * t);
}

// springEase uses mass 1. Express the response in the local clock's units.
export function messageSpring(response: number, damping: number, duration: number) {
  const frequency = 2 * Math.PI / response;
  return springEase(frequency ** 2, 2 * damping * frequency, duration);
}

const unfold = cubicBezier(.46, 0, .59, 1);
const relax = messageSpring(1.5, .8, 1);

// Each edge reaches rest once. Only the paint past that edge springs back.
export function editAxis(time: number, peak: number) {
  const progress = unfold(clamp(time / peak));
  const stretch = 1 - clamp(relax(clamp((time - peak) / (1 - peak))));
  return { progress, stretch };
}

// Ease the distance along the arc so changing its aspect ratio doesn't
// move the acceleration into a different part of the gesture.
export function messagePath(dx: number, dy: number) {
  const steps = 48, distances = [0];
  const point = (u: number) => {
    const bend = 2 * u * (1 - u);
    return { x: dx * (bend * .94 + u * u), y: dy * (bend * .14 + u * u) };
  };
  let previous = point(0);
  for (let i = 1; i <= steps; i++) {
    const next = point(i / steps);
    distances.push(distances[i - 1] + Math.hypot(next.x - previous.x, next.y - previous.y));
    previous = next;
  }
  const length = distances[steps];
  const duration = Math.min(510, Math.max(330, 290 + length * .24));
  function at(ms: number) {
    const progress = messageEase(clamp(ms / duration));
    if (!length || progress === 1) return { x: dx, y: dy, progress };
    const distance = length * progress;
    let i = 1;
    while (i < steps && distances[i] < distance) i++;
    const fraction = (distance - distances[i - 1]) / (distances[i] - distances[i - 1]);
    return { ...point((i - 1 + fraction) / steps), progress };
  }
  return { duration, at };
}
