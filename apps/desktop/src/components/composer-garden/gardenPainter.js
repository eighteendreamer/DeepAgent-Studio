import { themes, creatures, clamp, rad, TAU, mix, phase, sm, rnd, g, boughY } from "./gardenArt.js";
const wingStudy = [
  {
    shell:
      "M0 0Q4 -1 9.2 -1.8C14 -2.56 20.5 -3.7 23.45 -2.1C25.1 -1.12 24.08 .72 22.5 1.37C18.1 3.22 11.68 2.39 7.72 1.68Q3.2 .76 0 .38Z",
    spar: "M.1 0Q4 -.93 9.2 -1.8C14 -2.56 20.5 -3.7 23.45 -2.1",
    vein: "M.8 .07Q5.5 -.6 9.3 -1.28L16.8 -1.98L21.5 -2.05Q23.3 -2.04 23.86 -.96M1 .28L6 .34L11.52 -.39L16.35 -.84Q21 -.87 23.61 -.04M4.12 .24L7.62 1.12L14 .44Q18.4 .06 22.83 1M9.22 -1.79L9.78 -.13L11.3 .72L14.69 2.29M11.55 -.4L14 .44L16.05 1.14L19.6 2.06",
    cells:
      "M3.2 -.36L3.6 .82M5.05 -.6L6 .3L6.8 1.43M7.25 -1L7.62 .09L7.62 1.12L8.19 1.77M12.1 -1.57L12.7 -.55L12.02 .65L12.27 1.18L11.77 2.06M14.4 -1.78L15 -.74L14 .44L13.68 1.69L13.38 2.19M16.8 -1.98L16.35 -.84L17 .32L16.05 1.14L16.16 2.36M18.58 -2.02L18.08 -.76L19.15 .38L18.39 1.17L18.7 1.89M20.63 -2.01L20.24 -.6L20.97 .58L20.2 1.5L20.46 1.9M22.32 -1.95L21.72 -.39L22.36 .83M17 .32L18.39 1.17L20.2 1.5L21.43 1.46M8.93 1L9.42 1.89",
    honey: "M0 0L7.9 -1.3L6.02 -.15L8.26 .27L5.3 .61L6.82 1.42L.1 .38Z",
    stigma: "M18.82 -2.68L21.81 -2.65L21.31 -1.75L18.12 -1.72Z",
    gleam: "M10.18 -1.16Q15 -2.09 17.6 -2.1L15.1 -1.41ZM16.96 .98Q20.8 1 22.3 .44Q20.61 1.84 16.96 .98",
  },
  {
    shell:
      "M0 -.04Q6.42 -1.06 12.32 -1.58C16.3 -1.95 20.44 -2.36 21.75 -.85C23.08 .69 20.59 2.7 17.25 3.2C13.96 3.74 11.89 3.06 8.7 3.69C5 4.38 3.72 2.9 1.84 1.68L0 .42Z",
    spar: "M0 -.04Q6.42 -1.06 12.32 -1.58C16.3 -1.95 20.44 -2.36 21.75 -.85",
    vein: "M.46 .15Q4.6 -.2 8.3 -.64L13.37 -1.15L19.15 -1.32Q20.9 -1.31 21.56 -.44M.4 .14L5.62 .6L9.25 .32L15.14 .02Q19.16 -.07 21.5 .6M1 .4L4.8 1.97L8.45 1.33Q15.92 .78 20.66 1.71M2.9 1.28L4.51 2.79L7.18 2.48L9.12 3.33M8.16 -1.13L9.25 .32L10.8 1.24L13.78 2.25L16.72 3.2M11.72 .2L13 1.06L16.55 1.92L19.21 2.59",
    cells:
      "M2.31 -.15L2.8 1.23M4.26 -.24L4.8 1.97L4.51 2.79L5 3.44M6.52 -.42L5.62 .6L6.45 1.67L7.18 2.48L6.6 3.67M8.07 .43L8.45 1.33L7.18 2.48M8.45 1.33L9.9 2.55L9.87 3.38M10.8 1.24L9.9 2.55L11.68 2.49L11.57 3.22M10.32 -.84L11.72 .2L10.8 1.24L11.68 2.49L13.2 2.97L14.23 3.32M13.37 -1.15L14.07 .04L13 1.06L13.78 2.25L13.2 2.97M15.94 -1.24L15.14 .02L15.57 1.14L14.89 1.55L15.1 2.65L14.74 3.3M17.49 -1.26L17.1 .1L17.64 1.25L16.55 1.92L16.72 3.2M19.15 -1.32L18.93 .18L19.42 1.45L18.4 2.4L18.42 2.89M20.45 -1.18L20.05 .29L20.66 1.71M9.9 2.55L8.27 2.99L7.84 3.8",
    honey:
      "M0 .03L8.4 -1.04L5.83 -.06L10 .16L7.1 .78L8.38 1.4L6.34 1.76L8.14 2.85L6.4 2.55L6.65 3.79Q4.2 3.52 1.8 1.6Z",
    stigma: "M16.88 -1.98L19.67 -1.84L19.25 -1.04L16.16 -1.01Z",
    gleam: "M9.41 -.48Q13.5 -1.1 15.85 -1.06L13.75 -.48ZM13.4 2Q17.6 2.43 20 1.66Q16.48 3.68 13.4 2",
  },
].map((parts) => Object.fromEntries(Object.entries(parts).map(([key, d]) => [key, new Path2D(d)])));
function wingPaint(c, rear, tilt) {
  const w = wingStudy[+rear];
  const film = c.createLinearGradient(1, 2, 21, -2);
  film.addColorStop(0, "#f6b03cdd");
  film.addColorStop(0.24, "#ffedbbbc");
  film.addColorStop(0.39, "#91d7cea1");
  film.addColorStop(0.61 + 0.11 * tilt, "#edfbffe3");
  film.addColorStop(0.85, "#8dd1deab");
  film.addColorStop(1, "#b0e7e5c9");
  c.fillStyle = film;
  c.fill(w.shell);
  c.fillStyle = "#f1992bc9";
  c.fill(w.honey);
  c.strokeStyle = "#3d858cbf";
  c.lineWidth = 0.39;
  c.stroke(w.shell);
  c.strokeStyle = "#377179ef";
  c.lineWidth = 0.48;
  c.stroke(w.spar);
  c.strokeStyle = "#39818cbe";
  c.lineWidth = 0.205;
  c.stroke(w.vein);
  c.strokeStyle = "#4a838b94";
  c.lineWidth = 0.113;
  c.stroke(w.cells);
  c.fillStyle = "#974229";
  c.fill(w.stigma);
  c.fillStyle = "#fffcf4ee";
  c.fill(w.gleam);
}
const flyPaths = new Map();
function pen(c, ink, d, width = 0) {
  let path = flyPaths.get(d);
  if (!path) {
    path = new Path2D(d);
    flyPaths.set(d, path);
  }
  if (width) {
    c.strokeStyle = ink;
    c.lineWidth = width;
    c.stroke(path);
  } else {
    c.fillStyle = ink;
    c.fill(path);
  }
}
function lacquerTail(c) {
  pen(
    c,
    "#89242b",
    "M-1 -1.38Q-3.6 -2.01 -5.68 -1.45C-10.58 -1.31 -17.8 -1.35 -20.54 -.7L-21.5 0L-20.39 .66Q-18.36 1.14 -6.3 1.29Q-3.4 1.97 -1 1.31Z",
  );
  pen(
    c,
    "#ed3d26",
    "M-1.32 -1.2Q-3.25 -1.81 -5.16 -1.36C-10.62 -1.2 -17.63 -1.25 -20.44 -.57L-20 .47Q-13.96 .81 -6.28 .75Q-2.69 1.2 -1 .89Z",
  );
  pen(
    c,
    "#ff8250",
    "M-2.06 -1.19Q-3.18 -1.74 -5.08 -1.29Q-15.63 -1.22 -19.66 -.66Q-16.34 -.22 -6.87 -.39Q-3.28 -.24 -2.06 -1.19Z",
  );
  for (const x of [-4.8, -7.6, -10.39, -12.94, -15.45, -17.59, -19.28]) {
    c.save();
    c.translate(x, 0);
    c.scale(1, 1.09 + x * 0.019);
    pen(c, "#b12722", "M0 -1.26Q-.47 -.24 -.06 1.33L-.69 1.29Q-.9 .06 -.39 -1.26Z");
    pen(c, "#ffcf75", "M.24 -.87L-.36 -.79L-.52 -.05L-.12 -.19Z");
    pen(c, "#6a2525", "M.58 1.23L-.43 1.39L-.51 .45Z");
    c.restore();
  }
  pen(c, "#4d292c", "M-19.8 -.78Q-20.92 -.68 -21.62 -.21L-21.9 -.42L-21.72 .03L-22 .38L-21 .39L-20.22 .72Z");
}
function dragonHead(c) {
  // Coral enamel on the thorax, and two separately lit compound eyes.
  oval(c, -0.17, 0, 3.63, 2.62, -0.07, "#942325");
  oval(c, -0.18, -0.22, 3.35, 2.22, -0.07, "#ee401e");
  pen(c, "#ff8230", "M-3.36 -.47Q-1.78 -3.58 2.33 -1.63L1.02 -.16Q-1.56 -1.17 -3.36 .12Z");
  pen(c, "#871f23", "M.4 -2.24L1.55 -.86L1.91 .34L.97 2.12L2.42 1.57L2.84 .19L2.35 -1.62Z");
  pen(
    c,
    "#ffd476",
    "M-2.88 -1.09Q-1.16 -2.57 .46 -1.72Q-.21 -1.1 -2.88 -1.09M1.61 1.07L2.37 -.63L2.36 .93L1.4 1.63Z",
  );
  pen(c, "#bc2722", "M-2.53 .42L-.39 -.27L1.45 .27L-.24 .69Z");
  oval(c, 3.84, 0, 2.39, 2.41, 0, "#75212b");
  oval(c, 4.96, 0, 1.49, 1.28, -0.1, "#ed5e29");
  oval(c, 5.92, -0.26, 0.52, 0.43, 0, "#ffd378");
  for (const side of [-1, 1]) {
    c.save();
    c.translate(4.23, side * 1.37);
    c.rotate(side * 0.38);
    oval(c, 0, 0, 1.9, 1.53, 0, "#712127");
    oval(c, 0.28, -0.04, 1.52, 1.44, 0, "#35212c");
    oval(c, 0.34, 0.57, 1.22, 0.69, -0.14, "#833030");
    oval(c, -0.4, -0.61, 1.03, 0.61, -0.28, "#dc4c2f");
    circle(c, 0.54, -0.57, 0.49, "#fffbe1");
    circle(c, 1.16, 0.01, 0.18, "#f8be7a");
    c.restore();
  }
}
function darter(c, x, y, bearing, pitch, beat, bank, still) {
  const dx = Math.cos(bearing),
    dy = Math.sin(bearing),
    depth = 0.68;
  const ax = Math.cos(pitch) * dx,
    ay = Math.cos(pitch) * dy * depth - Math.sin(pitch),
    arch = phase(pitch, 0.22, 1.14);
  c.save();
  c.translate(x, y);
  c.lineCap = c.lineJoin = "round";
  // The tail tilts down to touch the surface independently of the wing plane.
  c.save();
  c.rotate(Math.atan2(ay, ax));
  c.scale(Math.hypot(ax, ay), 1);
  lacquerTail(c);
  c.restore();
  for (const side of [-1, 1]) {
    c.save();
    c.transform(dx, dy * depth, -side * dy, side * dx * depth, 0, 0);
    pen(
      c,
      "#633128",
      "M1.68 1.2L3.56 3.66L5.22 3.17M.35 1.3L1.21 4.4L3.14 5.34M-.86 .8L-2.8 4.95L-5.19 5.53",
      0.49,
    );
    c.restore();
  }
  for (const rear of [true, false]) {
    const lift = still ? 0.08 : Math.sin(beat + (rear ? 1.88 : 0));
    for (const side of [-1, 1]) {
      const back = side * dx < 0;
      const spread = (rear ? -0.42 : 0.337) - 0.062 * lift - 0.055 * bank + (rear ? -0.08 : 0.08) * arch;
      const reach = (rear ? 0.935 : 1) - 0.133 * lift * lift;
      const rise = -0.156 * lift + side * bank * 0.065 - arch * 0.22;
      c.save();
      c.transform(dx, dy * depth, -dy, dx * depth, 0, 0);
      c.translate(rear ? -1.22 : 0.77, side * 0.96);
      // Project the common upstroke into screen space, even midway through a turn.
      c.transform(spread + (dy * rise) / depth, side * reach + (dx * rise) / depth, -1, 0, 0, 0);
      c.globalAlpha *= back ? 0.87 : 0.98;
      wingPaint(c, rear, lift);
      c.restore();
    }
  }
  c.save();
  c.translate(1.39 * dx, dy * depth);
  c.scale(dx, 1);
  pen(c, "#592a27", "M.54 1.6Q3.31 2.47 3.27 3.05L5.18 3.38M-.42 2L.93 3.78L2.28 4.02", 0.42);
  c.restore();
  c.save();
  c.rotate(Math.atan2(dy * depth - 0.29 * Math.sin(pitch), dx));
  c.scale(1 - 0.21 * dy * dy, 1);
  dragonHead(c);
  c.restore();
  c.restore();
}

// Settle in the opening between two flowers, with room for the abdomen
// behind the thorax. The two passes stop in different parts of the pond.
function opening(a, width, dir) {
  const target = width * (dir > 0 ? 0.39 : 0.62);
  let best = target,
    score = Infinity;
  for (let j = 1; j < a.stems.length; j++) {
    const l = a.stems[j - 1],
      r = a.stems[j],
      p = l.x + l.hx,
      q = r.x + r.hx;
    const mid = (p + q) / 2;
    if (mid > width - 19) break;
    const loss = Math.abs(mid - target) + 1.2 * Math.max(0, 48 - q + p);
    if (loss < score) {
      score = loss;
      best = mid;
    }
  }
  return best;
}
function waterTouch(c, x, y, age) {
  if (age < 0 || age >= 1.34) return;
  c.save();
  c.translate(x, y);
  c.lineCap = "round";
  const alpha = c.globalAlpha;
  for (let i = 0; i < 2; i++) {
    const v = (age - 0.135 * i) / (1.34 - 0.3 * i);
    if (v < 0 || v >= 1) continue;
    const radius = 1 + (1 - (1 - v) ** 2) * (i ? 16 : 25);
    c.globalAlpha = alpha * (1 - phase(v, 0.09, 1));
    c.lineWidth = (1.02 - 0.53 * v) * (i ? 0.86 : 1);
    c.beginPath();
    c.ellipse(0, 0, radius, radius * 0.172 + 0.4, 0, 0, TAU);
    c.strokeStyle = i ? "#78c8c7" : "#489fae";
    c.stroke();
    c.beginPath();
    c.ellipse(0, -0.18, radius * 0.96, radius * 0.152 + 0.4, 0, 0.62, 1.68);
    c.strokeStyle = "#f2fff3";
    c.stroke();
  }
  const lift = clamp(age / 0.39);
  if (lift < 1) {
    c.globalAlpha = alpha * (1 - lift * lift);
    water(c, 1.56 * lift, -6 * Math.sin(lift * Math.PI), 1.36 - lift);
  }
  c.restore();
}
function pondFlight(a, t, edge, flight, still, fall) {
  const c = a.c,
    clock = t + 0.82,
    pass = Math.floor(clock / 6.4),
    v = clock - pass * 6.4;
  const dir = pass % 2 ? -1 : 1,
    cycle = (TAU * t) / 12.8;
  const turn = phase(v, 5.47, 6.4),
    bank = Math.sin(Math.PI * turn);
  // Blend the two resting places instead of switching stems mid-compression.
  const range = fall && a.motion.from?.a === 0 ? a.w : fall?.A;
  const stop = fall
    ? mix(opening(a, range, dir), opening(a, fall.B, dir), clamp((range - flight) / Math.max(1, range - fall.B)))
    : opening(a, flight, dir);
  const start = dir > 0 ? 0.096 : 0.904;
  const arrive = phase(v, 0.27, 1.92),
    depart = phase(v, 3.48, 5.86);
  const tap = 2.92;
  const dive = phase(v, 2.12, tap) * (1 - phase(v, tap, 3.55));
  const bend = phase(v, 2.38, tap) * (1 - phase(v, tap, 3.6));
  // Move the thorax just a few pixels into the gap on approach. The tail
  // curves downward, then lags behind on the way up.
  const orbit = (0.076 + 0.12 * Math.sin(cycle * 6) + 0.038 * Math.sin(cycle * 13)) * (1 - bend) + 0.36 * bend;
  const yaw = dir > 0 ? mix(orbit, Math.PI - orbit, turn) : mix(Math.PI - orbit, orbit, turn);
  const pitch = mix(0.018 + 0.064 * Math.sin(cycle * 6 + 0.28), 1.17, bend);
  const length = 21.9,
    waterline = -5.3;
  const tailY = length * (Math.sin(1.17) - 0.68 * Math.cos(1.17) * Math.sin(0.36));
  const cruise = -51.2 + 2.24 * Math.sin(cycle * 6) + 1.54 * Math.cos(cycle * 9 + 0.5) + 6 * bank;
  const bob = 2.58 * Math.cos(cycle * 5) + 1.7 * Math.sin(cycle * 10);
  const px = mix(mix(flight * start, stop, arrive), flight * (1 - start), depart);
  const x = px + (1 - dive) * bob + dir * bank * 6;
  const y = mix(cruise, waterline - tailY, dive);
  const u = (a.skimmer ??= { dx: 0, vx: 0, lift: 0, vy: 0, stamp: t, pass: -1 });
  const dt = clamp(t - u.stamp, 0, 0.12);
  u.stamp = t;
  const p = a.pointer,
    contact = p && !still ? 1 - phase(Math.hypot(p.x - x, p.y - y), 8, 52) : 0;
  if (still) {
    u.dx = u.vx = u.lift = u.vy = 0;
    u.pass = -1;
  }
  spring(u, "dx", "vx", contact * 16 * Math.tanh((x - (p?.x ?? x)) / 13), dt, 10, 9);
  spring(u, "lift", "vy", contact, dt, 11, 8);
  const fx = x + u.dx,
    fy = y - Math.min(5 + dive * 10, 57 + y) * u.lift;
  const beat = 64 * cycle + 0.62 * Math.sin(cycle * 7) + 1.25 * (phase(v, 2.68, 3.55) - phase(v, 4.25, 5.61));
  // Lock the wake to the actual strike, even as the garden shrinks or the
  // insect flies away. A pointer can interrupt the visit before contact.
  if (!still && v >= tap && v < tap + 0.13 && u.pass !== pass) {
    u.pass = pass;
    u.contact = u.lift < 0.11 && fx < edge - 4;
    u.wake = fx - length * Math.cos(1.17) * Math.cos(yaw);
  }
  if (u.pass === pass && u.contact) {
    c.save();
    c.globalAlpha *= phase(edge - u.wake, -7, 13);
    waterTouch(c, u.wake, waterline, v - tap);
    c.restore();
  }
  c.globalAlpha *= phase(edge - fx, -10, Math.min(45, flight * 0.084));
  darter(c, fx, fy, yaw, pitch, beat, dir * bank + 0.007 * u.vx, still);
}

// Two independent lobes: the rounded hindwing stays a beat behind the sail.
function drawVisitor(a, k, x, y, dir, s, tilt, wingTime, still = false, settle = 0) {
  const c = a.c;
  c.save();
  c.translate(x, y);
  c.scale(s * dir, s);
  c.rotate(tilt);
  const flutter = 0.5 + 0.5 * Math.cos(wingTime * 16),
    up = still ? 0.75 : 0.23 + 0.77 * flutter;
  if (k < 2) {
    const beat = wingTime * 14 + 0.73 * Math.sin(4 * wingTime);
    const fold = still ? 1 : settle;
    const stroke = mix(0.61 + 0.35 * Math.cos(beat), 0.78, fold);
    const trail = mix(0.64 + 0.31 * Math.cos(beat - 0.57), 0.78, fold);
    const spread = mix(0.54 + 0.44 * Math.cos(beat + 0.72), 0.48, fold);
    c.save();
    c.globalAlpha *= 0.82;
    a.icon(k + 3, -0.71, -0.2, -0.12 - 0.2 * spread, -0.69, 0.84 * trail);
    a.icon(k + 1, -0.46, -0.1, -0.56 - 0.37 * spread, -0.78, 0.86 * stroke);
    c.restore();
    a.icon(k + 3, -0.29, -0.14, 0.02 + 0.18 * trail, 1, trail);
    a.icon(k + 1, 0, -0.29, 0.43 + 0.34 * stroke, 0.97, stroke);
    a.icon(0, 0, 0);
  } else if (k === 3) {
    const beat = wingTime * 36 + 0.5 * Math.cos(5 * wingTime);
    const fold = still ? 1 : settle;
    const lift = mix(0.69 + 0.3 * Math.cos(beat), 0.71, fold);
    a.icon(6, 1, -1.67, -0.34, 0.66, lift);
    a.icon(5, 0, 0);
    a.icon(6, 0.86, -1.96, 0.11 + 0.32 * lift, 0.94, mix(0.67 + 0.33 * Math.cos(beat + 0.68), 0.87, fold));
  } else {
    a.icon(k === 5 ? 7 : k === 4 ? 11 : k - 6, 0, 0);
    if (!still && k !== 4) {
      c.fillStyle = k === 5 ? "#745952" : "#698587";
      c.beginPath();
      c.moveTo(0, -3);
      c.quadraticCurveTo(-2, -6 - up * 6, -11, -4 - up * 10);
      c.quadraticCurveTo(-7, -1, 0, -3);
      c.fill();
    }
  }
  c.restore();
}
function seasons(a, t, edge, still, fall = null) {
  const k = a.k,
    c = a.c,
    scene = a.motion,
    seedbed = scene.kind === "grow" && scene.a === 0;
  const entered = fall && scene.from?.a === 0;
  const fade = entered ? 1 - phase(fall.u, 0, 0.28) : 0;
  const flight = seedbed ? (scene.b * a.w) / 100 : mix(edge, a.w, fade);
  const span = Math.max(0, flight - 36),
    r = phase(edge, 38, 111);
  if (!r) return;
  c.save();
  c.globalAlpha *= r;
  if (k === 2) {
    pondFlight(a, t, edge, flight, still, fall);
    c.restore();
    return;
  }
  const peak = (s) => 0.5 - 0.5 * Math.cos(TAU * s);
  if (k === 1 || k === 4 || k === 5) {
    const gap = k === 5 ? 22 : k === 4 ? 155 : 89,
      count = Math.ceil(a.w / gap);
    for (let i = 0; i < count; i++) {
      const v = (rnd(i, 2) + t / (k === 5 ? 4.8 + rnd(i) * 3 : k === 4 ? 5.2 : 4.4)) % 1;
      const home = (i + 0.22 + 0.56 * rnd(i, 17)) * gap;
      const x = home + 7 * Math.sin(v * 6 + i * 23) + 13 * (v - 0.5),
        y = -62 + v * 62;
      c.save();
      c.globalAlpha *= phase(v, 0, 0.15) * (1 - phase(v, 0.77, 1)) * phase(edge - x, 3, 32);
      if (k === 5) {
        const z = 0.8 + rnd(i) * 1.6;
        if (i % 4 === 0) star(c, x, y, z + 1.9, "#8cb6cf", 6);
        else circle(c, x, y, z, "#94bbd6");
      } else {
        const size = k === 1 ? 0.71 + rnd(i) * 0.49 : 0.43 + rnd(i) * 0.17;
        a.icon(k === 1 ? 12 : 11, x, y, 5 * v + i, size * (0.22 + 0.78 * Math.cos(i + v * 9)), size);
      }
      c.restore();
    }
  }

  const u = (t / [13, 15, 10, 11, 18, 16][k] + 0.15 * k + 0.24) % 1;
  const track = (v) => 0.026 + 0.932 * peak(v - 0.03) + 0.016 * Math.sin(3 * TAU * v);
  const sweep = track(u);
  let x = 12 + span * clamp(sweep),
    y = -48 + 4 * Math.sin(t * 2.45) + 6 * Math.cos(t * 1.12 + 0.38),
    tilt = 0.12 * Math.sin(t * 3.4),
    dir = Math.sin((u - 0.03) * TAU) > 0 ? 1 : -1,
    scale = 1;
  if (k === 4) {
    y = -42 - 9 * Math.sin(t * 0.91);
    tilt = t * 1.36;
    dir = 1;
    scale = 0.75;
  }
  const landing = 1 - phase(Math.sin(t * 1.47 + k), -0.97, -0.39);
  let sit = false;
  if (k === 5) {
    const v = u * 8,
      i = Math.floor(v),
      j = v - i,
      hop = phase(j, 0.43, 1);
    const point = (i) => {
      const ratio = peak(i / 8);
      const perch = (limit) => {
        const perches = a.stems.filter((p) => p.x < limit - 38),
          s = perches[Math.round(ratio * (perches.length - 1))];
        return s ? [s.x + s.hx, s.y + s.hy - 11] : [15 + Math.max(0, limit - 27) * ratio, -36];
      };
      if (!fall && scene.kind !== "grow") return perch(flight);
      if (!fall && seedbed) return perch(flight);
      const source = perch(fall ? (entered ? a.w : fall.A) : (scene.a * a.w) / 100),
        dest = perch(fall ? fall.B : (scene.b * a.w) / 100),
        z = phase(fall ? fall.u : scene.u, 0.04, 0.79);
      return [mix(source[0], dest[0], z), mix(source[1], dest[1], z) - 13 * Math.sin(z * Math.PI)];
    };
    const p0 = point(i),
      p1 = point(i + 1);
    x = mix(p0[0], p1[0], hop);
    y = mix(p0[1], p1[1], hop) - 14 * Math.sin(hop * Math.PI) + 0.62 * Math.sin(t * 2);
    sit = j < 0.45;
    tilt = sit ? 0.1 * Math.sin(t * 7) : 0;
    dir = u > 0.5 ? -1 : 1;
    scale = 0.97;
  } else if (k < 2 || k === 3) {
    y += 9 * landing;
    tilt += 0.29 * landing;
  }
  {
    const v = (t / 8) % 1,
      s = a.stems[1],
      z = phase(edge - s.x, 44, 73);
    if (z && k < 5) {
      c.save();
      c.globalAlpha *= z;
      a.icon(14, s.x + s.hx * peak(v), s.y + s.hy * peak(v), Math.PI * sm((v - 0.4) * 5) - 1.57, 0.8);
      c.restore();
    }
  }

  if (fall && k !== 5) {
    const glide = phase(fall.u, 0.06, 0.34) * (1 - phase(fall.u, 0.69, 0.97));
    const land = phase(fall.u, 0.72, 0.89) * (1 - phase(fall.u, 0.89, 1));
    // Carry the current flight path back with the flowers; never chase the outer tip.
    x += (edge - 15 - x) * (0.09 * glide + 0.18 * land);
    y = mix(y, -48 - 5 * Math.sin(Math.PI * fall.u) + 3 * Math.sin(fall.u * 12), glide);
    y = mix(y, -44 - (0.08 * span) / 10, land * 0.68);
    if (k !== 4) {
      const dt = 0.032,
        du = dt / [13, 15, 10, 11, 18, 16][k],
        dv = dt / 3.5;
      const place = (h) =>
        12 +
        Math.max(0, mix(fall.A, fall.B, sweepProgress(clamp(fall.u + h * dv))) - 27) * clamp(track(u + h * du));
      const vx = place(1) - place(-1);
      if (glide > 0.08 && Math.abs(vx) > 0.04) dir = vx > 0 ? 1 : -1;
      tilt -= 0.21 * glide;
      sit = land > 0.92;
    }
  }
  if (seedbed || entered)
    c.globalAlpha *= mix(1, phase(edge - x, 6, Math.min(65, a.w * 0.075)), seedbed ? 1 : fade);
  drawVisitor(
    a,
    k,
    clamp(x, 9, flight - 4),
    Math.max(-54, y),
    dir,
    scale,
    tilt,
    t,
    still || sit,
    phase(landing, 0.65, 1),
  );
  c.restore();
}

function circle(c, x, y, r, col) {
  if (r <= 0) return;
  c.beginPath();
  c.arc(x, y, r, 0, TAU);
  c.fillStyle = col;
  c.fill();
}
function star(c, x, y, r, col, n = 4) {
  c.beginPath();
  for (let j = 0; j < n * 2; j++) {
    let a = (j * Math.PI) / n,
      d = j % 2 ? r * 0.3 : r;
    c.lineTo(x + Math.cos(a) * d, y + Math.sin(a) * d);
  }
  c.closePath();
  c.fillStyle = col;
  c.fill();
}
function oval(c, x, y, rx, ry, rad, col) {
  c.beginPath();
  c.ellipse(x, y, Math.abs(rx), Math.abs(ry), rad, 0, TAU);
  c.fillStyle = col;
  c.fill();
}
function water(c, x, y, r) {
  if (r < 0.15) return;
  circle(c, x, y, r, "#50aac5");
  circle(c, x - 0.1 * r, y - 0.16 * r, 0.88 * r, "#afe5ec");
  circle(c, x - 0.3 * r, y - 0.38 * r, 0.32 * r, "#f6fffc");
  circle(c, x + 0.44 * r, y + 0.24 * r, 0.18 * r, "#e0ffff");
}

const sz = 2,
  unit = 80,
  across = 12;
const pos = (i) => [(i % across) * unit, Math.floor(i / across) * unit + 160];
const pose = (e) => (e.getAttribute("transform") || "0 0 0 1 1").match(/-?[\d.]+/g).map(Number);
const at = (c, [x, y, deg, sx, sy]) => {
  c.translate(x, y);
  c.rotate(rad(deg));
  c.scale(sx, sy);
};
function brush(node) {
  const num = (key) => Number(node.getAttribute(key)),
    ink = node.getAttribute("fill"),
    outline = node.getAttribute("stroke");
  const alpha = node.hasAttribute("opacity") ? num("opacity") : 1;
  if (node.localName === "g") {
    const tr = pose(node),
      kids = [...node.children].map(brush);
    return (c) => {
      c.save();
      at(c, tr);
      c.globalAlpha *= alpha;
      for (const draw of kids) draw(c);
      c.restore();
    };
  }
  const path = node.localName === "path" ? new Path2D(node.getAttribute("d")) : new Path2D();
  if (node.localName === "ellipse") path.ellipse(num("cx"), num("cy"), num("rx"), num("ry"), 0, 0, TAU);
  const weight = num("stroke-width") || 1;
  return (c) => {
    const before = c.globalAlpha;
    c.globalAlpha = before * alpha;
    if (ink && ink !== "none") {
      c.fillStyle = ink;
      c.fill(path);
    }
    if (outline) {
      c.strokeStyle = outline;
      c.lineJoin = c.lineCap = "round";
      c.lineWidth = weight;
      c.stroke(path);
    }
    c.globalAlpha = before;
  };
}
function sheet(k, dark, band) {
  const spec = themes[k],
    bark = dark ? "#bd9486" : "#765246";
  const patterns = [],
    stems = [],
    twigs = [];
  const insert = (art, shift = 62) => {
    const i = patterns.length,
      [x, y] = pos(i);
    patterns.push(g(art, x + 40, y + shift));
    return i;
  };
  const icons = creatures().map((c) => insert(c, 40));
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const sprig = (i, x) => {
    svg.innerHTML = spec.fn(i, x, spec.woody && i === 0).replaceAll("var(--bark)", bark);
    const crowns = Array.from(svg.querySelectorAll(".bloom,.cherryHead,.crown")).map((n, idx, all) => {
      const el = n.parentElement,
        [dx, dy, angle, sx, sy] = pose(el);
      const frame = insert(g(n.outerHTML, 0, 0, angle, sx, sy), 40);
      const parts = [...n.children].map((e, j) => ({
        draw: brush(e),
        lag: rnd(j + i * 41, idx) * 0.18,
        petal: e.localName === "g",
      }));
      const bud = k === 4 || (k === 2 && parts.length === 1);
      const tint = n.querySelector('path[fill^="#"]')?.getAttribute("fill") || spec.inks[i % spec.inks.length];
      el.remove();
      return { dx, dy, frame, parts, angle, sx, sy, bud, tint, main: idx === all.length - 1 };
    });
    const complete = insert(svg.innerHTML),
      leaves = [];
    for (const el of [...svg.children]) {
      if (el.localName !== "g") continue;
      const [x, y, deg, sx, sy] = pose(el);
      leaves.push({ x, y, deg, sx, sy, draw: [...el.children].map(brush) });
      el.remove();
    }
    const main = crowns.at(-1);
    const height = Math.max(6, ...crowns.map((b) => -b.dy), ...leaves.map((b) => -b.y));
    return {
      frame: complete,
      wood: [...svg.children].map(brush),
      leaves,
      crowns,
      height,
      hx: main.dx,
      hy: main.dy,
      x,
      i,
      y: spec.woody ? boughY(x) * phase(x, 0, 9) : 0,
    };
  };
  // The first plant has a permanent root too, even in a 2% conversation.
  for (let i = 0, x = 3; x < band; x += spec.step + (rnd(i++, 7) - 0.5) * spec.jitter) stems.push(sprig(i, x));
  let backdrop = spec.base(band);
  if (spec.woody) {
    svg.innerHTML = backdrop.replaceAll("var(--bark)", bark);
    for (const el of [...svg.children]) {
      if (el.localName !== "g") continue;
      const [x, y, angle, sx, sy] = pose(el);
      twigs.push({ x, y, frame: insert(g(el.innerHTML, 0, 0, angle, sx, sy), 40) });
      el.remove();
    }
    backdrop = svg.innerHTML;
  }
  const H = Math.ceil(patterns.length / across) * unit + 160;

  const canvas = document.createElement("canvas");
  canvas.width = Math.max(band, across * unit) * sz;
  canvas.height = H * sz;
  const ctx = canvas.getContext("2d");
  ctx.scale(sz, sz);
  svg.innerHTML = (g(backdrop, 0, 65) + g(spec.front?.(band) || "", 0, 145) + patterns.join("")).replaceAll(
    "var(--bark)",
    bark,
  );
  for (const node of svg.children) brush(node)(ctx);
  return { canvas, stems, icons, twigs };
}
// A damped spring integrated analytically, independent of display refresh rate.
function spring(s, key, velocity, goal, dt, drag, omega) {
  const x = s[key] - goal,
    v = s[velocity],
    sn = Math.sin(omega * dt),
    cs = Math.cos(omega * dt),
    decay = Math.exp(-drag * dt);
  s[key] = goal + decay * (x * cs + ((v + drag * x) * sn) / omega);
  s[velocity] = decay * (v * cs - ((drag * v + (drag * drag + omega * omega) * x) * sn) / omega);
}
const rest = () => ({ bend: 0, vel: 0, head: 0, spin: 0, open: 0, rate: 0, kick: 0 });

const plantWindow = (ms) => 1 - Math.min(0.61, 1380 / ms);
export class GardenPainter {
  // Finish a shoot before starting the next one when usage streams in rapidly.
  // A compression can interrupt growth at the exact age of the visible plants.
  motion = { kind: "idle", p: 0, a: 0, b: 0, u: 1, ms: 0 };
  elapsed = 0;
  advance(target, dt, quiet) {
    this.quiet = quiet;
    this.physics(dt);
    this.elapsed = quiet ? 0 : this.elapsed + dt;
    let s = this.motion;
    if (quiet) s = { kind: "idle", p: target, a: target, b: target, u: 1, ms: 0 };
    else if ((s.kind === "idle" && s.p !== target) || (s.kind === "grow" && target < s.p)) {
      const grow = target > s.p,
        distance = Math.abs(s.p - target);
      s = {
        kind: grow ? "grow" : "back",
        a: s.p,
        b: target,
        p: s.p,
        u: 0,
        ms: grow ? Math.min(2200, 540 + distance * 18) : Math.min(3100, 630 + distance * 32),
        from: s.kind === "grow" ? s : undefined,
      };
    }
    if (s.kind !== "idle") {
      s.u = clamp(s.u + (dt * 1000) / s.ms);
      s.p = mix(s.a, s.b, s.kind === "grow" ? clamp(s.u / plantWindow(s.ms)) : sweepProgress(s.u));
      if (s.u >= 1) s = { kind: "idle", p: s.b, a: s.b, b: s.b, u: 1, ms: 0 };
    }
    this.draw(s, this.elapsed);
    return s.kind;
  }
  constructor(el, k, dark, thumbnail) {
    this.k = k;
    this.spec = themes[k];
    this.c = el.getContext("2d");
    this.pointer = null;
    this.stirring = false;
    this.thumbnail = thumbnail;
    this.dark = dark;
    this.quiet = thumbnail;
  }
  resize(width, height, ratio) {
    if (width <= 0 || height <= 0) return;
    const scale = height / 78;
    const w = Math.max(45, width / scale - 36),
      r = clamp(ratio, 1, 2);
    const canvas = this.c.canvas;
    if (this.w === w && this.r === r && this.scale === scale) return;
    this.w = w;
    this.r = r;
    this.scale = scale;
    canvas.width = Math.round(width * r);
    canvas.height = Math.round(height * r);
    const x = canvas.width / (w + 36),
      y = canvas.height / 78;
    this.c.setTransform(x, 0, 0, y, 18 * x, 77 * y);
    this.c.imageSmoothingQuality = "medium";
    if (!this.canvas || this.band < w) {
      this.band = this.thumbnail ? Math.ceil(w) : Math.max(960, Math.ceil(w / 240) * 240);
      const atlas = sheet(this.k, this.dark, this.band);
      this.canvas = atlas.canvas;
      this.stems = atlas.stems;
      this.twigs = atlas.twigs;
      this.icons = atlas.icons;
      this.flex = this.stems.map(rest);
    }
  }
  touch(x, y, stamp) {
    if (!this.flex || this.quiet) return;
    const old = this.pointer;
    this.stirring = true;
    this.pointer = { x, y, stamp };
    if (!old) return;
    const dx = x - old.x,
      dy = y - old.y,
      duration = Math.max(4, stamp - old.stamp);
    if (Math.abs(dx) < 0.05) return;
    // The whole pointer segment participates, even when one frame crosses many flowers.
    const speed = clamp(dx / Math.min(duration, 44), -2.2, 2.2);
    for (const s of this.stems) {
      if (s.x > this.edge + 3) break;
      const cx = s.x + s.hx,
        cy = s.y + s.hy;
      const v = clamp(((cx - old.x) * dx + (cy - old.y) * dy) / (dx * dx + dy * dy));
      const dist = Math.hypot(cx - old.x - v * dx, (cy - old.y - v * dy) * 1.08);
      const fx = this.flex[s.i];
      fx.kick = clamp(
        fx.kick +
          Math.sign(dx) *
            Math.min(Math.abs(dx), 45) *
            (0.051 + 0.061 * Math.abs(speed)) *
            (1 - phase(dist, 5, 44)),
        -6.3,
        6.3,
      );
    }
  }
  release() {
    this.pointer = null;
    this.stirring = true;
  }
  physics(dt) {
    if (!this.flex || !this.stirring) return;
    if (this.quiet) {
      this.flex = this.stems.map(rest);
      this.stirring = false;
      this.pointer = null;
      return;
    }
    let awake = false;
    const p = this.pointer;
    for (const s of this.stems) {
      const b = this.flex[s.i],
        rooted = s.x <= this.edge;
      let deflect = 0,
        over = 0;
      if (p && rooted) {
        const dx = s.x + s.hx - p.x,
          dy = s.y + s.hy - p.y;
        const dist = Math.hypot(dx, dy * 0.91);
        const side = Math.tanh(dx / 12);
        deflect = side * (1 - phase(dist, 8, 60)) * 0.32;
        over = 1 - phase(dist, 3, 22);
      }
      const compliance = (this.spec.woody ? 0.53 : 0.94) * (0.79 + 0.34 * rnd(s.i, 5));
      b.vel = clamp(b.vel + b.kick * compliance, -7.8, 7.8);
      b.kick = 0;
      spring(b, "bend", "vel", deflect * compliance, dt, 11.6, 14.6);
      spring(b, "head", "spin", b.bend, dt, 12.2, 17);
      spring(b, "open", "rate", over, dt, 13, 7);
      if (
        Math.abs(b.vel) +
          Math.abs(b.spin) +
          Math.abs(b.rate) +
          Math.abs(b.bend) +
          Math.abs(b.open) +
          Math.abs(b.head) >
        0.0006
      )
        awake = true;
    }
    this.stirring = awake || !!p;
  }
  frame(n, base = 40) {
    const [sx, sy] = pos(n);
    this.c.drawImage(this.canvas, sx * sz, sy * sz, unit * sz, unit * sz, -40, -base, unit, unit);
  }
  icon(i, x, y, r = 0, s = 1, sy = s) {
    const c = this.c;
    c.save();
    c.translate(x, y);
    c.rotate(r);
    c.scale(s, sy);
    this.frame(this.icons[i]);
    c.restore();
  }

  ornaments(A, B = A, clock = 0) {
    const c = this.c;
    for (const bud of this.twigs) {
      if (bud.x >= A) break;
      const margin = this.k === 1 ? 25 : 13;
      const from = phase(A - bud.x, 0, margin),
        to = phase(B - bud.x, 0, margin);
      const time = clock - 0.66 * clamp((A - bud.x) / Math.max(0.01, A - B));
      const bend = phase(time, 0.066, 0.174),
        amount = mix(from, to, bend);
      if (amount <= 0.002) continue;
      c.save();
      c.translate(bud.x, bud.y + (bud.x > B ? bend * bend * 11 : 0));
      c.rotate((1 - amount) * 0.49);
      c.scale(amount, amount);
      this.frame(bud.frame);
      c.restore();
    }
  }

  ground(q, front = false, old = q, end = q, clock = 0) {
    if ((front && !this.spec.front) || q <= 0) return;
    const c = this.c,
      row = (front ? 80 : 0) * sz,
      woody = this.spec.woody;
    const seam = woody ? 0 : this.k === 2 ? 17 : 13;
    const left = Math.max(0, q - seam);
    if (left > 0.01) {
      if (this.k === 3 && !this.quiet) {
        for (let i = 0; i < left; i += 5) {
          const w = Math.min(left - i, 5),
            v = 1 + 0.045 * Math.sin(this.elapsed * 2.24 - i * 0.034);
          c.drawImage(this.canvas, i * sz, row, w * sz, 66 * sz, i, -65 * v, w, 66 * v);
        }
      } else c.drawImage(this.canvas, 0, row, left * sz, 66 * sz, 0, -65, left, 66);
    }
    const span = old - end,
      rim = span > 0 ? mix(old, end, clamp((clock - 0.249) / 0.66)) : q;
    if (rim - left < 0.01) return;
    for (let x = left; x < rim; x += 1 / this.r) {
      const width = Math.min(rim - x, 1 / this.r);
      const v =
        span > 0 && x > end ? phase(clock - (0.66 * (old - x)) / span, 0.134, 0.249) * phase(x - end, 0, 6) : 0;
      const grow = woody ? 1 : phase(mix(old, end, phase(clock, 0.73, 0.892)) - x, 0, seam);
      const off = (woody ? 33 : this.k === 3 ? 42 : 29) * v * v;
      if (grow > 0.001)
        c.drawImage(this.canvas, x * sz, row, width * sz, 66 * sz, x, -65 * grow + off, width, 66 * grow);
    }
  }
  value(s, q) {
    if (!s.i) return clamp(q / Math.min(10, this.w * 0.024));
    if (s.x >= this.w - 3) return 0;
    return clamp((q - s.x) / Math.min(this.w - s.x, 9));
  }
  age(s, state, q) {
    const end = this.value(s, q);
    if (state.kind !== "grow" || this.quiet || end <= 0) return end;
    const v0 = this.value(s, (state.a * this.w) / 100);
    if (v0 === 1) return 1;
    const duration = state.ms || 11500,
      begin = (state.a / 100) * this.w;
    const start = s.i === 0 ? 0 : clamp((s.x - begin) / Math.max(0.001, ((state.b - state.a) * this.w) / 100));
    const span = plantWindow(duration);
    const life = (1 - span) * (0.82 + 0.18 * rnd(s.i, 11));
    const normal = clamp((state.u - start * span) / life);
    return Math.min(end, mix(v0, this.value(s, (state.b * this.w) / 100), normal));
  }
  // A closed calyx precedes the unfolding petals. The flower's centre is last.
  flower(b, s, v, t, fx, opt) {
    const c = this.c;
    const lag = b.main ? 0 : 0.084;
    const z = phase(v, 0.45 - lag, 0.69 - lag),
      op = phase(v, 0.57 - lag, 0.97 - lag);
    const lean = fx.head - fx.bend;
    const pulse = fx.open * (b.main ? 1 : 0.58);
    if (z <= 0) return;
    const fan = Math.sin(op * Math.PI);
    c.save();
    c.translate(b.dx, b.dy);
    c.rotate((opt.twist || 0) + lean * 0.84 + fx.bend * 0.21 + Math.sin(s.i * 5) * 0.047 * pulse);
    const wide = (1 + 0.105 * pulse) * (opt.hx ?? 1) * (opt.head ?? 1);
    const high = (1 + 0.092 * pulse) * (opt.hy ?? 1) * (opt.head ?? 1);
    c.scale(wide, high);
    if (op >= 0.9999) {
      this.frame(b.frame);
      c.restore();
      return;
    }
    if (!b.bud && op < 0.82) {
      c.save();
      c.scale(z * (1 - 0.66 * op), z);
      c.globalAlpha *= 1 - phase(op, 0.28, 0.82);
      const tint = b.tint;
      oval(c, 0, -2.3, 2.1 + op, 3.6, 0.03, tint);
      oval(c, -1.4, -0.3, 1, 2.67, -0.49, "#608948");
      oval(c, 0.96, -0.25, 0.85, 2.6, 0.38, "#78a253");
      c.restore();
    }
    c.rotate(rad(b.angle) - 0.29 * (1 - op));
    c.scale(b.sx * (0.16 + 0.84 * op + 0.056 * fan) * z, b.sy * (0.29 + 0.71 * op + 0.12 * fan) * z);
    if (b.bud) c.globalAlpha *= z;
    else c.globalAlpha *= phase(v, 0.495 - lag, 0.66 - lag);
    for (const part of b.parts) {
      const unfurl = part.petal ? phase(op, part.lag, 0.88 + part.lag * 0.65) : phase(op, 0.38, 1);
      if (!unfurl) continue;
      c.save();
      if (part.petal) {
        c.rotate((1 - unfurl) * (0.41 - part.lag * 4));
        c.scale(0.28 + 0.72 * unfurl, 0.24 + 0.76 * unfurl);
      } else c.scale(unfurl, unfurl);
      part.draw(c);
      c.restore();
    }
    c.restore();
  }
  plant(st, v, t, opt = {}) {
    if (v <= 0.0001) return;
    const c = this.c,
      fx = this.flex[st.i];
    const breeze = this.quiet
      ? 0
      : (this.spec.woody ? 0.024 : 0.052) *
        (Math.sin(t * 1.58 - st.x * 0.022) + 0.44 * Math.sin(t * 2.74 + st.i * 3.45));
    const up = phase(v, 0, 0.68),
      lift = phase(v, 0.49, 0.69) * (1 - phase(v, 0.69, 0.92));
    const grow = up + lift * 0.032,
      uncoil = Math.sin(Math.PI * up);
    c.save();
    c.translate(opt.x ?? st.x, st.y + (opt.y ?? 0));
    c.rotate(breeze + fx.bend * 0.77 + (opt.r || 0) + (0.06 + Math.sin(st.i * 3.7) * 0.13) * uncoil);
    c.transform(1, 0, -fx.bend * 0.21, 1, 0, 0);
    c.scale(opt.sx ?? 1, opt.sy ?? 1);
    if (v > 0.99999 && Math.abs(fx.head - fx.bend) < 0.001 && Math.abs(fx.open) < 0.003) {
      this.frame(st.frame, 62);
    } else {
      // Stem and side shoots stay attached to the same base; leaves have separate hinges.
      c.save();
      c.scale(0.19 + 0.81 * up, grow);
      for (const draw of st.wood) draw(c);
      c.restore();
      for (const leaf of st.leaves) {
        const h = clamp(-leaf.y / st.height);
        const onset = 0.059 + 0.29 * h;
        const open = phase(v, onset, onset + 0.315);
        if (open <= 0) continue;
        c.save();
        c.translate(leaf.x * (0.19 + 0.81 * up), leaf.y * grow);
        const dir = leaf.deg < 0 ? -1 : 1;
        c.rotate(rad(leaf.deg) - dir * (1 - open) * 0.8 + (fx.head - fx.bend) * 1.22 - dir * 0.09 * fx.open);
        c.scale(leaf.sx * open, leaf.sy * open * (1 + 0.068 * Math.sin(open * Math.PI) + 0.065 * fx.open));
        for (const draw of leaf.draw) draw(c);
        c.restore();
      }
    }
    for (const b of st.crowns) {
      c.save();
      c.translate(b.dx * (0.19 + 0.81 * up - 1), b.dy * (grow - 1));
      this.flower(b, st, v, t, fx, opt);
      c.restore();
    }
    c.restore();
  }
  draw(state, t) {
    if (!this.canvas) return;
    const c = this.c,
      q = (this.w * state.p) / 100;
    this.elapsed = t;
    this.motion = state;
    this.edge = q;
    c.clearRect(-18, -77, this.w + 36, 79);
    if (!q && state.kind !== "back") return;
    c.save();
    c.beginPath();
    c.rect(-18, -77, this.w + 36, 77.6);
    c.clip();
    if (state.kind === "back" && !this.quiet) {
      tuckGarden(this, (state.a * this.w) / 100, (state.b * this.w) / 100, state.u, t);
    } else {
      this.ground(q);
      this.ornaments(q);
      for (const s of this.stems) {
        if (s.x > q && s.i) break;
        const stage = this.age(s, state, q);
        this.plant(s, stage, t);
      }
      this.ground(q, true);
      seasons(this, t, q, this.quiet);
    }
    c.restore();
  }
}

// One moving bend drives the stems, their understory, and the location of the visitor.

const tuckClock = (u) => u - 0.034 * Math.sin(TAU * u);
function sweepProgress(u) {
  const v = clamp((tuckClock(u) - 0.145) / 0.676),
    s = 0.14;
  if (v < s) return (v * v) / (2 * s * (1 - s));
  if (v > 1 - s) return 1 - ((1 - v) * (1 - v)) / (2 * s * (1 - s));
  return (v - 0.5 * s) / (1 - s);
}
function rim(a, A, B, clock, front) {
  if (front && !a.spec.front) return;
  a.ground(mix(A, B, clamp((clock - 0.134) / 0.66)), front, A, B, clock);
}
function tuckGarden(a, A, B, u, t) {
  const D = A - B,
    clock = tuckClock(u),
    q = mix(A, B, sweepProgress(u));
  rim(a, A, B, clock, false);
  a.ornaments(A, B, clock);
  function tuck(st, v) {
    const d = clamp((A - st.x) / D);
    const delay = 0.66 * d + 0.008 * (rnd(st.i, 6) - 0.5);
    const local = clamp((clock - delay) / 0.276);
    if (local <= 0) {
      a.plant(st, v, t);
      return;
    }
    if (local >= 1) return;
    const stretch = phase(local, 0, 0.22) * (1 - phase(local, 0.22, 0.48));
    const bow = phase(local, 0.14, 0.56) * (1 - phase(local, 0.67, 1));
    const sink = phase(local, 0.22, 0.995);
    const h = Math.max(19, -st.y - Math.min(...st.crowns.map((h) => h.dy)));
    const bend = a.spec.woody ? 0.092 : 0.17,
      angle = bend * (0.85 + 0.25 * rnd(st.i, 3));
    const follow = phase(local, 0.31, 0.82);
    // Stretch from the base, then allow the flower head to follow the stem.
    a.plant(st, v, t, {
      sy: 1 + stretch * clamp(2.35 / h, 0.033, 0.083) - 0.058 * bow,
      y: (h + 20) * sink,
      r: angle * (0.26 * stretch - bow),
      twist: angle * (0.72 * bow - 2.35 * follow),
      hx: 1 - 0.23 * follow,
      hy: 1 - 0.075 * follow,
    });
  }
  for (const st of a.stems) {
    const full = a.motion.from ? a.age(st, a.motion.from, A) : a.value(st, A);
    if (full <= 0) continue;
    const end = a.value(st, B);
    if (end === full) {
      const distance = B - st.x;
      const pulse =
        clamp(1 - distance / 100) *
        Math.sin((u - 0.72) * TAU * 4) *
        phase(u, 0.72, 0.85) *
        (1 - phase(u, 0.85, 1));
      a.plant(st, full, t, { r: -0.074 * pulse });
    } else if (end > 0) {
      a.plant(st, mix(full, end, phase(clock, 0.635, 0.833)), t);
    } else tuck(st, full);
  }
  rim(a, A, B, clock, true);
  seasons(a, t, q, false, { A, B, u });
}
