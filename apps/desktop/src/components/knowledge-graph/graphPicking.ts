const RADIUS = 6;
const CELL = 2 * RADIUS;

// Index orthographic projections lazily. Orbiting never updates this grid.
export function createGraphPicker(positions: Float32Array) {
  const count = positions.length / 3;
  const next = new Int32Array(count);
  const xy = new Float64Array(count * 2);
  let heads = new Int32Array(0);
  let columns = 0, rows = 0;

  function project(matrix: readonly number[], width: number, height: number) {
    columns = Math.ceil(width / CELL) + 2;
    rows = Math.ceil(height / CELL) + 2;
    if (heads.length !== columns * rows) heads = new Int32Array(columns * rows);
    heads.fill(-1);
    for (let i = 0; i < count; i++) {
      const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
      const px = (1 + (x * matrix[0] + y * matrix[4] + z * matrix[8] + matrix[12])) * width / 2;
      const py = (1 - (x * matrix[1] + y * matrix[5] + z * matrix[9] + matrix[13])) * height / 2;
      if (px < -RADIUS || px > width + RADIUS || py < -RADIUS || py > height + RADIUS) continue;
      xy[2 * i] = px;
      xy[2 * i + 1] = py;
      const cell = (1 + Math.floor(py / CELL)) * columns + 1 + Math.floor(px / CELL);
      next[i] = heads[cell];
      heads[cell] = i;
    }
  }

  function nearest(x: number, y: number) {
    let best = RADIUS * RADIUS, index = -1;
    const col = 1 + Math.floor(x / CELL), row = 1 + Math.floor(y / CELL);
    for (let r = Math.max(0, row - 1); r <= Math.min(rows - 1, row + 1); r++) {
      for (let c = Math.max(0, col - 1); c <= Math.min(columns - 1, col + 1); c++) {
        for (let i = heads[r * columns + c]; i >= 0; i = next[i]) {
          const dx = xy[2 * i] - x, dy = xy[2 * i + 1] - y;
          const d = dx * dx + dy * dy;
          if (d < best || (d === best && i < index)) { best = d; index = i; }
        }
      }
    }
    return index;
  }
  return { project, nearest };
}
