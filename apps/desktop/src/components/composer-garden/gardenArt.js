// Local vector artwork. Each flower is assembled from a stem, hinged leaves and petals.
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const f = (n) => Math.round(n * 100) / 100;
const rnd = (n, t = 1) => {
  const r = Math.sin(n * 318.47 + 78.233 * t + 1.91) * 43758.5453;
  return r - Math.floor(r);
};
const pick = (list, n) => list[(n + list.length * 100) % list.length];
const many = (qty, fn) => Array.from({ length: qty }, (_, i) => fn(i)).join("");
const tag = (nm, a, c = "") => "<" + nm + " " + a + ">" + c + "</" + nm + ">";
function g(content, x = 0, y = 0, deg = 0, s = 1, sy = s, attrs = "") {
  return tag(
    "g",
    `transform="translate(${f(x)} ${f(y)}) rotate(${f(deg)}) scale(${f(s)} ${f(sy)})" ${attrs}`,
    content,
  );
}
const group = (cls, c, opts = "") => tag("g", 'class="' + cls + '" ' + opts, c);
const shape = (d, col, ex = "") => `<path d="${d}" fill="${col}" ${ex}/>`;
const line = (d, col, weight = 1, extra = "") =>
  shape(
    d,
    "none",
    `stroke="${col}" stroke-width="${weight}" stroke-linecap="round" stroke-linejoin="round" ${extra}`,
  );
const ell = (x, y, rx, ry, col, ex = "") =>
  `<ellipse cx="${f(x)}" cy="${f(y)}" rx="${rx}" ry="${ry}" fill="${col}" ${ex}/>`;
const dot = (x, y, r, col, ex = "") => ell(x, y, r, r, col, ex);
const repeatPetal = (n, fn, offset = 0) => many(n, (i) => g(fn(i), 0, 0, (360 * i) / n + offset));
const grassCols = ["#6e9e58", "#8cb85a", "#74a97f", "#3b8662", "#a3b84d", "#679459"];
const leaf = (len, wide, shade, curve = 0) =>
  shape(`M0 0Q${-wide} ${-len * 0.54} ${curve} ${-len} Q${wide} ${-len * 0.53} 0 0Z`, shade);
function grass(i) {
  let t = many(4, (j) => {
    const r = rnd(13 * i + j, 1),
      l = 4 + r * r * 11;
    return g(leaf(l, 0.75 + r * 1.5, pick(grassCols, i * 7 + j), 1.6), j - 1, 0, -66 + j * 36 + 12 * r);
  });
  if (i % 4 == 2)
    t += g(
      line("M0 0q-1 -11 0 -21", "#8baa54", 0.84) +
        many(4, (q) => g(leaf(4, 1.3, "#b4bd56"), -0.35, -11 - q * 2.7, q % 2 ? -36 : 19)),
      0,
      0,
      -12,
      1,
      0.7 + rnd(i) * 0.4,
    );
  return t;
}
function meadowHead(type, i) {
  const pal = [
    ["#fffdf5", "#f2e6c9", "#f4ac1b"],
    ["#ff785c", "#e94a3c", "#712f2e"],
    ["#7e90f6", "#5a69cf", "#2d429a"],
    ["#ffd54f", "#ffad21", "#c4771f"],
    ["#faa6b2", "#e97d93", "#ed8a39"],
  ][type];
  let n = [11, 6, 6, 6, 7][type];
  const d = [
    "M0 -.4 C-1.6 -3.9 -1.8 -7.9 .3 -7.7 C2.1 -7.5 1.35 -3.7 0 -.4Z",
    "M0 0C-2.6 -1.5 -5.6 -6 -3.9 -7.7 Q-3 -8.8 -2.1 -8.1 Q-.9 -9.6 .4 -8.5 Q3 -9.7 3.9 -7.5C4.5 -5 2.9 -1 0 0",
    "M0 0L-3.4 -5.9 -1.5 -5.4 -.7 -7.4 .8 -6 2.4 -6.9 2.6 -4.6Z",
    "M0 0 C-2 -1.1 -4.1 -4.1 -2.3 -6Q-.6 -7.2 .5 -6.7 C3.5 -7 4 -3.2 0 0",
    "M0 0 Q-3 -2 -3.3 -5.6 Q-3 -8 -1 -7 Q.6 -8.4 1.2 -7.3 C4.5 -8.1 3.2 -2 0 0",
  ][type];
  let petals = repeatPetal(
    n,
    (j) =>
      g(
        shape(d, j % 3 === 1 ? pal[1] : pal[0], type === 0 ? 'stroke="#caba94" stroke-width=".37"' : "") +
          (type === 1 || type === 4 ? line("M0 0L.25 -4", pal[1], 0.64) : ""),
        0,
        0,
        rnd(i + j, 5) * 8,
        0.99,
        0.86 + rnd(i + j, 4) * 0.24,
      ),
    8,
  );
  let pollen =
    dot(0, 0, type === 0 ? 2.8 : 2.35, pal[2]) +
    many(7, (j) =>
      dot(Math.cos(j * 0.9) * 1.65, Math.sin(j * 0.9) * 1.65, 0.35, type === 1 ? "#ffcb45" : "#ffea99"),
    ) +
    dot(-0.4, -0.4, 0.7, "#ffcc58");
  return group("bloom", petals + pollen);
}
function meadow(i, x, tip) {
  const type = tip ? 1 : pick([0, 3, 2, 1, 0, 4, 3, 0, 2, 1, 4, 0, 3], i);
  const h = tip ? 30 : pick([32, 19, 25, 40, 24, 31, 17, 38, 28, 23, 34, 16, 26], i) + rnd(i) * 4;
  const lean = tip ? 0 : (rnd(i, 7) - 0.5) * 10;
  const green = pick(["#478355", "#387958", "#66994d", "#467953"], i);
  let plant = line(`M0 0Q${-lean * 0.24 - 2} ${-h * 0.5} ${lean} ${-h}`, green, 1.12);
  plant += many(3, (j) =>
    g(
      leaf(8 + rnd(i, j) * 5, 2.6 + j * 0.36, pick(grassCols, i + j), -2),
      lean * (0.09 * j + 0.025) - 0.7,
      -4 - j * h * 0.18,
      (j % 2 ? 1 : -1) * (41 + rnd(i + 3, j) * 24),
    ),
  );
  if (!tip && i % 3 === 0)
    plant += line("M-1 -8Q-9 -13 -10 -19", green, 0.85) + g(meadowHead(3, i), -10, -20, -30, 0.5);
  const size = tip ? 1.1 : 0.78 + 0.4 * rnd(i, 11);
  plant += g(meadowHead(type, i), lean, -h, lean * 2, size, size * (0.75 + 0.25 * rnd(i, 5)));
  return plant;
}
function sprinkle(i) {
  const col = pick(["#ffb823", "#f7f2da", "#f4896a", "#8f93ee"], i);
  return (
    line("M0 0Q1 -5 -2 -10", "#8fab65", 0.8) +
    g(
      repeatPetal(4, () => ell(0, -1.5, 1, 1.4, col)),
      -2,
      -10,
      21,
    ) +
    dot(-2, -10, 0.92, "#cf8125")
  );
}
// Flowering cherry. A tapering continuous bough and pairs of smaller asymmetric shoots.
function cherry(i, tone, large) {
  const p = [
    ["#f5a4af", "#f7c1c6", "#d44f75"],
    ["#ffdfdf", "#fff0ec", "#ed8293"],
    ["#f188a1", "#f5a5b9", "#ad3d62"],
  ][tone];
  const petal = (j) =>
    shape(
      "M0 0 C-2.2 -1.1 -5.7 -5.2 -3.4 -8.1 Q-2.5 -9.6 -.7 -9.8 L.2 -8.4 L1.3 -9.8 Q4.6 -9.5 4.1 -6.2 Q3.7 -2.7 0 0Z",
      p[(i + j) % 2],
      `stroke="${p[2]}" stroke-width=".22"`,
    ) + shape("M0 0Q-2 -2 -2 -5 Q0 -2 1.6 -5 Q1.5 -1.2 0 0", p[2], 'opacity=".44"');
  return group(
    "cherryHead",
    repeatPetal(5, petal, i * 29) +
      dot(0, 0, 2.25, p[2]) +
      repeatPetal(
        large ? 10 : 6,
        (k) => line("M0 0L0 -3.6", "#b84657", 0.42) + dot(0, -(k % 2 === 0 ? 3.4 : 3.8), 0.62, "#f9c656"),
      ),
  );
}
function sakura(i, x, tip) {
  const wood = "var(--bark)",
    dx = tip ? -4 : i % 3 === 0 ? -16 : 10,
    tall = tip ? 26 : pick([23, 13, 33, 8, 18, 30, 14], i);
  let a = line(`M0 0 L${dx * 0.55} ${-tall * 0.38} L${dx * 0.7} ${-tall * 0.75} L${dx} ${-tall}`, wood, 1.5);
  let v = tip ? -1 : i % 2 ? 1 : -1;
  a += g(leaf(13, 4.4, "#8ea16c", -3), dx * 0.7, -tall * 0.7, -v * 47);
  a += g(leaf(10, 3, "#acb876", -2), dx * 0.4, -tall * 0.35, v * 63);
  a += line(`M${dx * 0.55} ${-tall * 0.38} l${v * 8} -6 l${v * 5} -1`, wood, 1);
  a += g(
    ell(0, -1.7, 2.2, 3.8, "#da6781") + ell(-0.45, -3, 1.15, 1.7, "#f8c6cb") + leaf(2.8, 1.7, "#865545"),
    dx * 0.55 + v * 13,
    -tall * 0.38 - 7,
    46 * v,
  );
  if (!tip && i % 3 !== 1) {
    const tx = dx * 0.42 - 10 * v,
      ty = -tall * 0.7;
    a +=
      line(
        "M" + dx * 0.55 + " " + -tall * 0.38 + " Q" + (tx + 2 * v) + " " + -tall * 0.43 + " " + tx + " " + ty,
        wood,
        1,
      ) + g(cherry(i + 3, 1, false), tx, ty, 18, 0.71);
  }
  if (!tip && i % 4 === 2)
    a +=
      line("M" + dx * 0.55 + " " + -tall * 0.38 + " l6 -7 7 -6", wood, 1) +
      g(cherry(i + 2, 0, false), dx * 0.55 + 13, -tall * 0.38 - 13, -20, 0.67);
  const s = tip ? 0.92 : 0.77 + 0.35 * rnd(i);
  return a + g(cherry(i, tip ? 2 : pick([0, 1, 0, 2, 1, 0], i), true), dx, -tall, i * 23, s);
}
const boughY = (x) => -6.3 + Math.sin(x * 0.047) * 2.5 + Math.cos(x * 0.092) * 1.6;
function bough(w) {
  let d = "M0 0";
  for (let x = 7; x < w + 10; x += 9) d += `L${x} ${f(boughY(x))}`;
  let offshoots = "";
  for (let i = 33; i < w; i += 62) {
    offshoots += g(
      line("M0 0l8 -6 3 -5 8 -3M8 -6l7 -1", "var(--bark)", 1) +
        g(leaf(8, 2.7, "#a6af63"), 15, -7, 68) +
        g(ell(0, -2.5, 2.7, 4, "#e8808e") + ell(0, -3.3, 1.4, 2, "#ffbfca"), 19, -14, 48),
      i,
      boughY(i),
    );
  }
  return line(d, "var(--bark)", 2.35) + line(d, "#ae7465", 0.55) + offshoots;
}
const TAU = 2 * Math.PI,
  mix = (a, b, p) => a + (b - a) * p;
const sm = (x) => clamp(x) ** 2 * (3 - 2 * clamp(x)),
  phase = (x, a, b) => sm((x - a) / (b - a));
const rad = (x) => (x * Math.PI) / 180;
const strand = (w, fn, space, start = 3) =>
  many(Math.max(0, Math.ceil((w - start) / space)), (i) =>
    g(fn(i), start + i * space + 0.23 * space * rnd(i), 0.1),
  );
const stem = (x, h, ink, bend = 2, sw = 1.15) => line(`M0 0Q${bend} ${f(-h * 0.52)} ${x} ${-h}`, ink, sw);
const head = (data, x, y, rot = 0, scale = 1) => g(group("crown", data), x, y, rot, scale);
function pad(i, spread = 1) {
  const c = pick(["#409980", "#6bb57d", "#3e9273", "#92bf75", "#61aa89"], i);
  return g(
    shape("M2 0 L9 -4C2 -7 -14 -5 -14 .3 C-14 5 3 7 12 3Q17 1 12 -2Z", c) +
      line("M1 0L-11 -2 M1 0L-8 3 M1 0L3 4 M1 0L-2 -4", "#d9efbd", 0.5) +
      ell(-4, -1.4, 1.25, 0.78, "#f6fdee"),
    0,
    0,
    pick([-13, 2, 8, -5], i),
    spread,
    0.83 * spread,
  );
}
function lotus(i, x, tip) {
  const h = tip ? 29 : pick([21, 34, 17, 30, 26, 38, 22], i),
    dx = tip ? 0 : pick([4, -5, 1, 6, -6, 2], i),
    green = "#488c63";
  let t = stem(dx, h, green, dx - 3, 1.15);
  if (!tip && i % 3 === 1) t += stem(-15, h * 0.6, "#5a9d7d", -5, 0.85) + g(pad(i + 1, 0.84), -15, -h * 0.6, 16);
  const petal = (a, b) =>
    shape("M0 1C-6 -2 -4.7 -9 0 -15C2.7 -10 5.1 -4 0 1Z", a, `stroke="${b}" stroke-width=".46"`) +
    shape("M0 1Q-1 -3 0 -14.7Q4 -6 0 1", b, 'opacity=".4"') +
    line("M0 0Q-2 -6 -1 -8", "#fff9e7", 0.46);
  const white = !tip && i % 4 === 0,
    pale = white ? "#fff9e7" : "#ffbecd",
    hot = white ? "#e8b980" : "#e85b90",
    light = white ? "#fffefa" : "#ffe5e5";
  if (!tip && i % 3 === 2)
    return t + head(g(petal(hot, pale) + g(leaf(7, 3, green), 0, 1, -23), 0, 0, -15, 0.87), dx, -h);
  let a = many(5, (k) => g(petal(k % 2 ? pale : light, hot), 0, 0, (k - 2) * 23, k == 2 ? 1.13 : 1));
  a += ell(0, -4, 3.8, 1.75, "#ffc134") + many(7, (j) => dot(j - 3, -5 - rnd(j) * 1.5, 0.65, "#e9a519"));
  a += many(4, (j) =>
    g(petal(j % 3 ? pale : light, hot), 0, 0, (j < 2 ? -1 : 1) * (j % 3 ? 45 : 74), j % 3 ? 0.6 : 0.96, 0.79),
  );
  return t + head(a, dx, -h, -dx, tip ? 1 : 0.75 + rnd(i, 4) * 0.36);
}
function pond(w) {
  let ripples = line("M0 -1H" + w, "#7bb6b0", 1.8);
  ripples += strand(
    w,
    (i) => line("M-9 -1H9M-4 -3H2", "#83c7ca", 0.88) + (i % 3 === 1 ? g(pad(i), 0, -6, 2, 0.86) : ""),
    21,
  );
  ripples += strand(
    w,
    (i) =>
      g(
        stem(0, 15, "#568e6a", 3, 0.9) +
          leaf(18, 1.35, "#4c986d", -6) +
          g(leaf(13, 2, "#7ab477"), 0, 0, 25) +
          ell(0.3, -17, 1.6, 4.6, "#a37337"),
        0,
        0,
        -5,
        0.75 + 0.44 * rnd(i),
      ),
    77,
    32,
  );
  return ripples + strand(w, (i) => g(pad(i, 0.82 + 0.38 * rnd(i)), 0, -4 - rnd(i) * 9, 7 * Math.sin(i)), 42, 9);
}
function sunflower(i, x, tip) {
  const h = tip ? 32 : pick([27, 40, 22, 32, 16, 37, 24, 35], i),
    dx = tip ? 0 : Math.round((rnd(i) - 0.5) * 12),
    sz = tip ? 1 : pick([0.85, 1, 0.61, 0.76, 0.59, 1.07, 0.68, 0.91], i);
  let t = stem(dx, h, "#637d33", -2, 1.55);
  const l = (c) =>
    shape("M0 0 Q-8 -10 -1 -12 Q5 -15 14 -4 Q8 -6 1 -2Z", c) + line("M0 0Q0 -12 12 -5", "#e5c759", 0.54);
  t +=
    g(l("#778d35"), dx * 0.18 - 1, -h * 0.34, -16, -0.76, 0.76) +
    g(l("#96a43d"), dx * 0.35 - 0.7, -h * 0.5, 13, 0.95);
  let a = repeatPetal(
    16,
    (j) =>
      g(
        shape("M-.9 -3Q-4 -8 .2 -13Q3.6 -8 1 -3Z", pick(["#ffaa19", "#ffcc2c", "#ed8521", "#ffbe15"], i + j)),
        0,
        0,
        0,
        1,
        0.84 + 0.2 * rnd(i, j),
      ),
    i * 57,
  );
  a +=
    repeatPetal(12, (j) => g(leaf(7, 2.08, j % 2 ? "#ffcf24" : "#ffe057"), 0, -3), 12) +
    dot(0, 0, 5.7, "#a24c18") +
    dot(0, 0, 4.4, "#753b24");
  a += many(33, (j) =>
    dot(
      Math.sqrt(j) * 0.84 * Math.cos(j * 2.4),
      Math.sqrt(j) * 0.84 * Math.sin(j * 2.4),
      0.46,
      j % 2 ? "#eba942" : "#cc7527",
    ),
  );
  return t + head(g(a, 0, 0, dx * 0.7, 0.92, 1), dx, -h, i * 32, sz);
}
function harvest(w) {
  const ear = (i) =>
    g(
      stem(0, 27, "#b2862a", 0, 0.78) +
        many(10, (j) =>
          g(
            leaf(7, 2, j % 3 ? "#e8b03d" : "#d79021", 0.7) + line("M0 -4L.6 -10", "#cc842b", 0.4),
            0,
            -13 - 1.52 * j,
            (j % 2 ? 1 : -1) * 29,
          ),
        ),
      0,
      0,
      pick([19, -10, -21, 4, -13], i),
      0.44 + 0.52 * rnd(i, 4),
    );
  return (
    strand(w, ear, 20) +
    strand(
      w,
      (i) =>
        many(4, (j) =>
          g(
            leaf(6 + rnd(i, j) * 10, 1.6, pick(["#95a43c", "#cf9e26", "#c1ab40", "#938435"], i + j), 1.4),
            j,
            0,
            -68 + j * 34 + 12 * rnd(i),
          ),
        ),
      8,
    )
  );
}
const fallColors = ["#cc3c25", "#ee5a2d", "#ff9526", "#bf3527", "#ed9629", "#e15221", "#e9761c", "#d83322"];
function mapleLeaf(i) {
  const edge =
    "M0 4L-7 7 -5 4 -10 2 -7 1 -13 -4 -7 -3 -8 -6 -4 -3 -5 -11 -1 -6 0 -14 2 -7 5 -11 4 -4 8 -7 7 -3 13 -5 9 0 11 1 6 2 7 5 2 3 0 4Z";
  return (
    shape(edge, pick(fallColors, i)) +
    shape("M0 -14L2 -7 5 -11 4 -4 8 -7 7 -3 13 -5 9 0 11 1 6 2 7 5 2 3 0 4Z", "#ffbe36", 'opacity=".32"') +
    line("M.3 8L0 -10 M0 2L-9 -2 M0 2L9 -3 M0 1L-4 -7 M0 1L4 -7", "#ffe4a9", 0.52)
  );
}
function twig(i, x, tip, winter = false) {
  const s = tip ? 1 : i % 2 === 1 ? 1 : -1,
    dx = tip ? 0 : pick([-4, 12, -5, -9, 5, 11, 2], i),
    h = tip ? 28 : pick([19, 31, 14, 36, 24, 16, 33], i);
  const ink = winter ? "#685255" : "#885543";
  let a = line(
    `M0 .5 L${dx * 0.25 - 2} ${-h * 0.49}l${dx * 0.58 + 2} ${-h * 0.22}L${dx} ${-h}l${-s * 4} -4`,
    ink,
    1.85,
  );
  a += line(`M${dx * 0.25 - 2} ${-h * 0.49} l${s * 9} -4 l${s * 5} -8l${s * 4} -2`, ink, 1.08);
  if (!tip && i % 4 !== 2)
    a += head(
      winter ? plum(i + 2) : mapleLeaf(i + 3),
      dx * 0.25 - 2 + s * 14,
      -h * 0.49 - 11,
      s * 63,
      winter ? 0.68 : 0.69,
    );
  if (!tip && i % 3 !== 1) {
    a += line(`M${dx * 0.83} ${-h * 0.71} l${-s * 10} -2 -2 -4`, ink, 1);
    a += head(winter ? plum(i + 1) : mapleLeaf(i + 5), dx * 0.83 - s * 10, -h * 0.71 - 3, -s * 53, 0.56);
  }
  if (winter) {
    a += g(
      ell(0, 0, 2.8, 3.7, "#b92444") + ell(-0.7, -1.2, 1.36, 1.7, "#fc6871"),
      dx * 0.25 - 2 + s * 18,
      -h * 0.49 - 14,
      s * 34,
      0.78,
    );
    if (i % 2 === 1) a += g(snowCap(7), dx * 0.25 - 2 + s * 7, -h * 0.49 - 3, s * -24, 0.87);
  }
  return (
    a +
    head(
      winter ? plum(i) : mapleLeaf(i),
      dx,
      -h,
      tip ? 0 : pick([27, -41, -18, 66, -12, 32, -60], i),
      tip ? 1 : 0.78 + 0.34 * rnd(i, 9),
    )
  );
}
function plum(i) {
  let pet =
    shape("M0 0C-15 -3 -4 -15 2 -10C6 -7 5 -3 0 0Z", pick(["#ce1742", "#df3454", "#eb3853", "#b82b48"], i)) +
    shape("M0 0C-5 -3 -6 -10 0 -10C-3 -6 1 -4 0 0", "#ff9690", 'opacity=".65"');
  return (
    repeatPetal(5, (j) => g(pet, 0, 0, 18, 0.78 + j * 0.023, 0.76 + rnd(i, j) * 0.16)) +
    dot(0, 0, 3, "#951831") +
    repeatPetal(9, (j) => line("M0 0L0 -3.8", "#ffcd7d", 0.4) + dot(0, -(3.5 + 0.86 * (j % 2)), 0.66, "#ffdf82")) +
    dot(0, 0, 1.6, "#ef9a37")
  );
}
function snowCap(l) {
  return g(
    shape(
      "M-11 0C-13 -4 -7 -4 -5 -4 Q-2 -9 3 -5Q11 -6 11 -2 Q10 0 4 -.2 Q2 5 -.5 1 Q-1.5 -1 -4 .5 Q-9 1 -11 0",
      "#d5e7f2",
      'stroke="#8daabc" stroke-width=".55"',
    ) + shape("M-10 -2Q-9 -4 -4 -3.5 Q-2 -8 3 -4 Q8 -5 10 -2Q3 -3 -1 -2Q-5 -1 -10 -2", "#fff"),
    0,
    0,
    0,
    l / 11,
    1,
  );
}
function wood(w, winter) {
  let d = "M0 0";
  for (let x = 13; x < w + 18; x += 14) d += `L${x} ${f(boughY(x))}`;
  return (
    line(d, winter ? "#674d4d" : "var(--bark)", 3.5) +
    line(d, winter ? "#988086" : "#b6815c", 1) +
    strand(
      w,
      (i) => {
        const x = i * 39 + 12;
        return g(
          winter ? snowCap(8 + rnd(i) * 7) : g(mapleLeaf(i + 4), 0, 0, 65, 0.46),
          0,
          boughY(x) - 1,
          6 * Math.sin(i),
        );
      },
      39,
      12,
    )
  );
}
const themes = [
  {
    fn: meadow,
    base: (w) => strand(w, grass, 8) + strand(w, sprinkle, 22, 16),
    front: (w) => strand(w, (i) => g(grass(i + 28), 0, 0, 2, 0.7, 0.57), 13),
    step: 25,
    jitter: 9,
    inks: ["#ff6b57", "#ffb91f", "#757df6", "#f59bad"],
  },
  {
    fn: sakura,
    base: bough,
    woody: true,
    step: 36,
    jitter: 13,
    inks: ["#f383a1", "#f6a5b1", "#ed7691", "#fad2cf"],
  },
  { fn: lotus, base: pond, step: 44, jitter: 14, inks: ["#d73c79", "#fc96b1", "#86b778", "#ffa1bd"] },
  { fn: sunflower, base: harvest, step: 32, jitter: 13, inks: ["#ed9c13", "#ed7421", "#9c8134", "#ffd234"] },
  { fn: twig, base: (w) => wood(w, false), woody: true, step: 31, jitter: 12, inks: fallColors },
  {
    fn: (i, x, t) => twig(i, x, t, true),
    base: (w) => wood(w, true),
    woody: true,
    step: 37,
    jitter: 17,
    inks: ["#dd2d54", "#9fbfd8", "#bc3144", "#bbdcea"],
  },
];

// Wings are drawn in their own coordinates, from hinge to tip. The outer
// margin and the leading vein need to survive even a one-pixel display.
function silk(blue, fore) {
  const rim = blue ? "#233953" : "#482c29";
  const field = blue ? "#489ce0" : "#ff9031";
  const lit = blue ? "#8fe8ef" : "#ffce4b";
  const vein = blue ? "#27618e" : "#ab481d";
  if (!fore)
    return (
      shape(
        "M.6 0C-2.1 .84 -8.17 -.16 -8.88 -2.56Q-10.61 -3.63 -9.41 -5.24Q-9.38 -7.43 -7.38 -7.53Q-4.55 -9.8 -.54 -4.4Z",
        rim,
      ) +
      shape("M-.27 -.65Q-5.8 -1.05 -7.56 -3.75C-9.39 -7.28 -4.83 -7.72 -1.08 -4.41Z", field) +
      shape("M-.5 -1.2L-5 -2.08L-4.56 -3.04L-7.48 -4.49L-6.61 -5.27Z", lit) +
      line("M0 0L-4.85 -5.55M-.3 -.46L-6.7 -3.94M-.6 -.64L-5.78 -2.08", vein, 0.42) +
      dot(-8.42, -4.32, 0.68, "#fffce2") +
      dot(-6.42, -1.85, 0.48, "#fffce2") +
      dot(-8.37, -6.27, 0.42, lit)
    );
  return (
    shape(
      "M-.36 .23C-3.08 -1.85 -6.82 -11.03 -6.49 -14.42Q-6.25 -16.67 -3.53 -15.77C.45 -14.52 4.06 -9.35 3.76 -6.55Q4.05 -5.39 3.27 -4.4Q3.49 -2.43 -.36 .23Z",
      rim,
    ) +
    shape(
      "M-.51 -.77C-3.09 -4.07 -5 -11.84 -4.58 -13.8L-2.05 -11.31L-.84 -11.68L.51 -9.16L1.39 -9.04Q4.05 -5.05 -.51 -.77Z",
      field,
    ) +
    shape(
      "M-1.04 -2.58Q-3.96 -8.38 -3.84 -12.49L-2.78 -10.99L-1.69 -10.04L-.78 -6.85L.18 -8.92L1.32 -7.22L.68 -4.59Z",
      lit,
    ) +
    line(
      "M-.63 -.63L-1.55 -5.6L-3.49 -11.83M-1.55 -5.6L-.44 -7.62L-1.05 -11.46M-.44 -7.62L1.47 -9.58M-.41 -.94L.62 -5.8L2.78 -6.86M.62 -5.8L-.44 -7.62M-.29 -1.04L2.51 -4.23",
      vein,
      0.46,
    ) +
    ell(-3.69, -13.91, 1.02, 0.64, "#fff6da") +
    dot(-1.25, -12.92, 0.64, "#fff7df") +
    dot(1, -10.56, 0.69, "#fff7df") +
    dot(2.53, -8.07, 0.44, "#fff7df") +
    dot(2.5, -4.77, 0.48, "#fff7df")
  );
}
function beeBody() {
  return (
    line(
      "M2 -2Q.4 -4.75 3 -5.5M4 -1Q5.5 -5.8 7.3 -4.88M4 2l1.34 2.58 2.07 .2M0 2l-1 3 -2.3 .6M-3 2l-2.7 2.7 -1.6 -.27",
      "#513727",
      0.69,
    ) +
    shape("M-10 0L-6 -1.86L-6 1Z", "#503226") +
    ell(-2.83, 0.11, 5.98, 4.07, "#442921") +
    ell(-2.96, -0.07, 5.24, 3.63, "#ffb21e") +
    shape(
      "M-6.4 -2.98Q-4.3 .12 -6.11 3.15L-4.23 3.84Q-1.99 .11 -4.11 -3.87ZM-2.06 -3.86Q.13 -.38 -1.99 3.7L.47 3.23L1 -3.41Z",
      "#533022",
    ) +
    shape("M-7.11 -1.78Q-4.43 -4.1 -1.7 -3.25L-2.21 -2.14Q-4.91 -2.67 -7.11 -1.1Z", "#ffda708f") +
    dot(1, -0.34, 4.17, "#663820") +
    dot(0.93, -0.54, 3.72, "#df7c1b") +
    shape(
      "M-2.9 -.42L-3.75 -.67L-2.44 -1.5L-3.18 -2.47L-1.66 -2.77L-1.5 -3.97L-.46 -3.5L.28 -4.93L1 -3.91L2.97 -4.17L2.31 -2.5L3 -2.1L2.12 -.8Q-.26 -2.57 -2.9 -.42Z",
      "#ffc747",
    ) +
    dot(4.7, -0.12, 3.31, "#482a22") +
    ell(5.26, -0.53, 1.91, 2.26, "#241e28") +
    dot(5.82, -1.47, 0.76, "#fff9ee") +
    dot(6.28, -0.12, 0.28, "#fff2bd") +
    dot(-3.88, 3.89, 1.68, "#f79b0f") +
    dot(-4.4, 3.49, 0.51, "#ffe396")
  );
}
function beeWing() {
  return (
    shape(
      "M0 .28C-3.72 -.65 -11.85 -3.56 -11.36 -8.11C-10.93 -12.47 -5.2 -10.63 -2.76 -7.27Q-.67 -4.52 0 .28Z",
      "#c8eef2d9",
      'stroke="#427683" stroke-width=".61"',
    ) +
    shape("M-10.92 -7.83Q-9.5 -12.35 -4.65 -8.1Q-8.91 -9.48 -10.92 -7.83Z", "#fff") +
    line(
      "M-.75 -.49L-5.67 -6.59L-9.87 -8.95M-3.78 -4.3L-5.96 -3.8L-10.67 -6.41M-5.96 -3.8L-5.67 -6.59L-4.63 -8.89",
      "#5595a2",
      0.46,
    )
  );
}

const eye = (x, y) => dot(x, y, 1.23, "#26222b") + dot(x + 0.28, y - 0.29, 0.36, "#fff");
function bird(hue) {
  return (
    shape("M-5 -3L-15 -7 -12 -3 -5 1", "#514749") +
    line("M-3 2l1 5 -2 0m6 -5 1 5h2", "#805036", 0.9) +
    shape("M-10 -5Q-5 -4 -2 -7C4 -13 11 -8 9 -3Q7 6 0 5Q-7 5 -10 -5", hue) +
    shape("M-6 1Q-1 1 1 -6Q4 -2 9 -4Q7 8 -3 4Z", "#ffeed2") +
    shape("M2 -5Q4 -3 9 -4Q9 -1 6 2Q1 2 2 -5", "#ed7b3e") +
    shape("M-9 -4Q-1 -7 2 -3Q-3 3 -9 -4", "#665351") +
    line("M-7 -3l4 1", "#f3c38e", 0.84) +
    eye(5.5, -6) +
    shape("M9 -6L13 -4L9 -3", "#734326")
  );
}
function creatures() {
  const feelers =
    line("M2.7 -1.36Q3.4 -6.32 5 -6.16M3 -1Q5.76 -5.45 7.07 -4.28", "#4a342c", 0.47) +
    dot(5.07, -6.21, 0.56, "#41282a") +
    dot(7.19, -4.26, 0.53, "#41282a");
  const body =
    feelers +
    line("M-.7 0L-2.31 2.39M1 -.88L2 1.45L4.29 1.9M2.38 -1L4.19 .32L5.41 .41", "#523126", 0.58) +
    shape("M-6 1Q-2 -1.58 .96 -1.85Q3 -3.25 4 -1.8Q.94 .88 -6 1.45Z", "#43262b") +
    dot(3.29, -1.68, 1.32, "#35232b") +
    dot(3.76, -2.19, 0.39, "#fffbe9");
  return [
    body,
    silk(false, true),
    silk(true, true),
    silk(false, false),
    silk(true, false),
    beeBody(),
    beeWing(),
    bird("#514646"),
    bird("#679167"),
    bird("#568099"),
    bird("#a57548"),
    mapleLeaf(1),
    shape("M0 0Q-8 -1 -4 -7L-2 -6 -1 -8 Q4 -6 0 0", "#fa9cb0") + line("M-1 -1L-3 -5", "#e97693", 0.6),
    shape("M0 3C-9 1 -6 -6 0 -9Q7 -4 0 3", "#77b663") + line("M0 3L0 -6", "#ebf5c8", 0.7),
    ell(0.5, 0, 3, 3, "#252429") +
      dot(-0.7, 0, 3.15, "#e63326") +
      dot(0, -1, 0.84, "#1c1615") +
      dot(-2, 1, 0.8, "#24201a") +
      line("M-4 0L2 0", "#34171d", 0.44),
  ];
}

export { themes, creatures, clamp, rad, TAU, mix, phase, sm, rnd, g, boughY };
