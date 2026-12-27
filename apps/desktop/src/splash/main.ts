import { invoke } from "@tauri-apps/api/core";
import { resolveVariant } from "../theme/themeBootstrap";
import { loadThemeState } from "../theme/themeStorage";

const INTRO_MS = 2040;
const WAIT_MS = 2400;

// 04 · 缩定与让位. The columns are frame (at 60 fps) and value. Keep the
// short handoff around frame 70 independent of the much slower scale settle.
type Track = readonly [number, number][];
const size: Track = [
  [0, 400], [4, 397], [8, 392], [12, 377], [16, 337], [18, 288], [20, 234],
  [24, 175], [28, 151], [32, 140], [36, 136], [40, 136],
];
const shift: Track = [
  [40, 0], [48, 2], [52, 4], [56, 8], [60, 14], [64, 24], [66, 32], [68, 45],
  [70, 106], [72, 166], [74, 180], [76, 188], [78, 194], [80, 198],
  [84, 204], [88, 208], [94, 210], [100, 212],
];
const reveal: Track = [
  [75, -.125], [80, .06], [85, .17], [90, .34], [95, .5],
  [100, .65], [105, .78], [110, .895], [120, 1.1],
];

const clamp = (value: number) => Math.max(0, Math.min(1, value));
const smooth = (t: number) => t * t * (3 - 2 * t);

// Monotone Hermite interpolation preserves velocity between samples without
// letting the mark overshoot a stationary keyframe on high refresh displays.
function sample(track: Track, frame: number) {
  const next = track.findIndex(([at]) => at > frame);
  if (next < 0) return track[track.length - 1][1];
  if (next === 0) return track[0][1];

  const slope = (i: number) =>
    (track[i + 1][1] - track[i][1]) / (track[i + 1][0] - track[i][0]);
  const velocity = (i: number) => {
    if (!i || i === track.length - 1) return 0;
    const left = slope(i - 1);
    const right = slope(i);
    return left * right <= 0 ? 0 : 2 * left * right / (left + right);
  };
  const [start, from] = track[next - 1];
  const [end, to] = track[next];
  const t = (frame - start) / (end - start);
  return from + (to - from) * smooth(t)
    + (end - start) * t * (1 - t) * ((1 - t) * velocity(next - 1) - t * velocity(next));
}

const brand = document.querySelector<HTMLElement>(".splash-brand")!;
const mark = brand.querySelector<HTMLElement>(".splash-mark")!;
const word = brand.querySelector<HTMLElement>(".splash-word")!;
const logo = mark.querySelector("img")!;
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const letters = Array.from(word.textContent!, (ch) => {
  const letter = document.createElement("span");
  letter.textContent = ch;
  return letter;
});
word.replaceChildren(...letters);

function pose(ms: number, offset: number) {
  const frame = ms * .06;
  const scale = sample(size, frame) / 136;
  const x = offset * (1 - sample(shift, frame) / 212);
  const y = -.1 * (1 - smooth(clamp((ms - 1090) / 220)));
  mark.style.transform = `translate(${x}px, ${y}em) scale(${scale})`;
  word.style.transform = `translateX(${x * .2}px)`;
  const progress = sample(reveal, frame);
  letters.forEach(({ style }, i) => {
    const t = clamp((progress - i / letters.length + .09) / .205);
    if (t === 0 || style.opacity === "1") return;
    style.opacity = String(t);
    style.transform = t === 1 ? "none" : `translateX(${(1 - t) * .115}em)`;
    style.filter = t === 1 ? "none" : `blur(${(1 - t) * 1.6}px)`;
  });
}

function showWait() {
  const status = brand.querySelector<HTMLElement>(".splash-status")!;
  const language = localStorage.getItem("appLanguage") || "zh";
  status.lang = language;
  status.textContent = language === "zh" ? "正在启动…"
    : language.startsWith("zh-") ? "正在啟動…" : language === "ja" ? "起動中…" : "Starting…";
  brand.classList.add("waiting");
}

async function start() {
  document.documentElement.dataset.theme = resolveVariant(loadThemeState().mode);
  // Settle the single layout measurement before revealing the transparent window.
  await Promise.allSettled([document.fonts.load('620 36px "DeepAgent Inter"'), logo.decode()]);
  const offset = (word.offsetWidth + parseFloat(getComputedStyle(brand).gap)) / 2;
  const started = performance.now();
  let request = 0;
  function finish() {
    cancelAnimationFrame(request);
    motion.removeEventListener("change", finish);
    pose(INTRO_MS, offset);
    // Only the shell knows when the main window is ready. Glimmer while it
    // catches up, without adding a second minimum display time.
    void invoke("splash_signal", { kind: "animation" }).catch(() => {
      // A standalone browser preview has no native startup gate.
    });
  }
  function tick(now: number) {
    const elapsed = Math.max(0, now - started);
    if (elapsed >= INTRO_MS) return finish();
    pose(elapsed, offset);
    request = requestAnimationFrame(tick);
  }
  window.setTimeout(showWait, WAIT_MS);
  brand.style.visibility = "visible";
  if (!logo.naturalWidth) mark.hidden = true;
  if (motion.matches || mark.hidden) return finish();
  motion.addEventListener("change", finish);
  tick(started);
}

void start();
