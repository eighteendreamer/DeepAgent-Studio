export interface ForceAtlasNode {
  node_id: string;
}

export interface ForceAtlasEdge {
  source: string;
  target: string;
  weight: number;
}

export interface ForceAtlasLayout {
  positions: Map<string, { x: number; y: number }>;
  width: number;
  height: number;
}

const PADDING = 80;
// Match the card drawn by ProjectMapGraphView (136×44) plus a small gap.
const CARD_W = 156;
const CARD_H = 64;

/**
 * ForceAtlas2 (Jacomy et al. 2014), Gephi linRepulsion + linAttraction + gravity.
 * Repulsion magnitude is scaling * (degree+1) * (degree+1) / distance.
 * Edge attraction is linear in distance. Gravity pulls toward the origin with
 * magnitude scaling * (degree+1) * gravity. Step size follows Gephi's swinging rule.
 */
export function layoutForceAtlas2(
  nodes: readonly ForceAtlasNode[],
  edges: readonly ForceAtlasEdge[],
): ForceAtlasLayout {
  const ids: string[] = [];
  const index = new Map<string, number>();
  for (const node of nodes) {
    if (index.has(node.node_id)) continue;
    index.set(node.node_id, ids.length);
    ids.push(node.node_id);
  }
  const count = ids.length;
  if (count === 0) return { positions: new Map(), width: 640, height: 640 };

  const x = new Float64Array(count);
  const y = new Float64Array(count);
  const columns = Math.ceil(Math.sqrt(count));
  const rows = Math.ceil(count / columns);
  const gap = 10;
  const originX = ((columns - 1) * gap) / 2;
  const originY = ((rows - 1) * gap) / 2;
  for (let i = 0; i < count; i += 1) {
    x[i] = (i % columns) * gap - originX;
    y[i] = Math.floor(i / columns) * gap - originY;
  }

  const degree = new Int32Array(count);
  const links: { source: number; target: number; weight: number }[] = [];
  for (const edge of edges) {
    const source = index.get(edge.source);
    const target = index.get(edge.target);
    if (source === undefined || target === undefined || source === target) continue;
    const weight = Number.isFinite(edge.weight) && edge.weight > 0 ? edge.weight : 1;
    links.push({ source, target, weight });
    degree[source] += 1;
    degree[target] += 1;
  }
  const mass = new Float64Array(count);
  for (let i = 0; i < count; i += 1) mass[i] = 1 + degree[i];

  const scaling = count >= 100 ? 2 : 10;
  const gravity = 1;
  const jitterTolerance = 1;
  let speed = 1;
  let speedEfficiency = 1;
  const dx = new Float64Array(count);
  const dy = new Float64Array(count);
  const oldDx = new Float64Array(count);
  const oldDy = new Float64Array(count);
  const iterations = count < 2 ? 0 : Math.min(280, Math.max(80, Math.round(12000 / Math.sqrt(count))));
  let step = 0;
  while (step < iterations) {
    step += 1;
    for (let i = 0; i < count; i += 1) {
      oldDx[i] = dx[i];
      oldDy[i] = dy[i];
      dx[i] = 0;
      dy[i] = 0;
    }

    for (let i = 0; i < count; i += 1) {
      for (let j = i + 1; j < count; j += 1) {
        let xDist = x[i] - x[j];
        let yDist = y[i] - y[j];
        let distanceSquared = xDist * xDist + yDist * yDist;
        if (distanceSquared <= 1e-8) {
          xDist = 0.01;
          yDist = (i + j) % 2 === 0 ? 0.01 : -0.01;
          distanceSquared = xDist * xDist + yDist * yDist;
        }
        const factor = (scaling * mass[i] * mass[j]) / distanceSquared;
        dx[i] += xDist * factor;
        dy[i] += yDist * factor;
        dx[j] -= xDist * factor;
        dy[j] -= yDist * factor;
      }

      const originDistance = Math.hypot(x[i], y[i]);
      if (originDistance > 0) {
        const factor = (scaling * mass[i] * gravity) / originDistance;
        dx[i] -= x[i] * factor;
        dy[i] -= y[i] * factor;
      }
    }

    for (const link of links) {
      const xDist = x[link.source] - x[link.target];
      const yDist = y[link.source] - y[link.target];
      const factor = -link.weight;
      dx[link.source] += xDist * factor;
      dy[link.source] += yDist * factor;
      dx[link.target] -= xDist * factor;
      dy[link.target] -= yDist * factor;
    }

    let totalSwinging = 0;
    let totalTraction = 0;
    for (let i = 0; i < count; i += 1) {
      if (!Number.isFinite(dx[i]) || !Number.isFinite(dy[i])) {
        dx[i] = 0;
        dy[i] = 0;
      }
      const swinging = Math.hypot(oldDx[i] - dx[i], oldDy[i] - dy[i]);
      totalSwinging += mass[i] * swinging;
      totalTraction += mass[i] * 0.5 * Math.hypot(oldDx[i] + dx[i], oldDy[i] + dy[i]);
    }
    if (totalSwinging === 0) break;

    const estimatedTolerance = 0.05 * Math.sqrt(count);
    const minTolerance = Math.sqrt(estimatedTolerance);
    let tolerance = jitterTolerance * Math.max(
      minTolerance,
      Math.min(10, (estimatedTolerance * totalTraction) / (count * count)),
    );
    const minEfficiency = 0.05;
    if (totalTraction > 0 && totalSwinging / totalTraction > 2) {
      if (speedEfficiency > minEfficiency) speedEfficiency *= 0.5;
      tolerance = Math.max(tolerance, jitterTolerance);
    }
    const targetSpeed = (tolerance * speedEfficiency * totalTraction) / totalSwinging;
    if (totalSwinging > tolerance * totalTraction) {
      if (speedEfficiency > minEfficiency) speedEfficiency *= 0.7;
    } else if (speed < 1000) {
      speedEfficiency *= 1.3;
    }
    speed += Math.min(targetSpeed - speed, 0.5 * speed);

    for (let i = 0; i < count; i += 1) {
      const swinging = mass[i] * Math.hypot(oldDx[i] - dx[i], oldDy[i] - dy[i]);
      const factor = speed / (1 + Math.sqrt(speed * swinging));
      const nextX = x[i] + dx[i] * factor;
      const nextY = y[i] + dy[i] * factor;
      if (Number.isFinite(nextX) && Number.isFinite(nextY)) {
        x[i] = nextX;
        y[i] = nextY;
      } else {
        dx[i] = 0;
        dy[i] = 0;
      }
    }
  }

  return frame(ids, x, y);
}

function frame(ids: readonly string[], x: Float64Array, y: Float64Array): ForceAtlasLayout {
  const count = ids.length;
  if (count === 1) {
    const positions = new Map<string, { x: number; y: number }>();
    positions.set(ids[0], { x: PADDING + CARD_W / 2, y: PADDING + CARD_H / 2 });
    return { positions, width: CARD_W + PADDING * 2, height: CARD_H + PADDING * 2 };
  }

  let minX = Infinity;
  let minY = Infinity;
  for (let i = 0; i < count; i += 1) {
    if (!Number.isFinite(x[i]) || !Number.isFinite(y[i])) {
      x[i] = 0;
      y[i] = 0;
    }
    minX = Math.min(minX, x[i]);
    minY = Math.min(minY, y[i]);
  }

  const nearest = medianNearest(x, y);
  const scale = nearest > 1e-4 ? CARD_W / nearest : CARD_W;
  for (let i = 0; i < count; i += 1) {
    x[i] = (x[i] - minX) * scale;
    y[i] = (y[i] - minY) * scale;
  }
  separateCards(x, y);

  let maxX = 0;
  let maxY = 0;
  minX = Infinity;
  minY = Infinity;
  for (let i = 0; i < count; i += 1) {
    minX = Math.min(minX, x[i]);
    minY = Math.min(minY, y[i]);
    maxX = Math.max(maxX, x[i]);
    maxY = Math.max(maxY, y[i]);
  }
  const positions = new Map<string, { x: number; y: number }>();
  for (let i = 0; i < count; i += 1) {
    positions.set(ids[i], {
      x: x[i] - minX + PADDING,
      y: y[i] - minY + PADDING,
    });
  }
  return {
    positions,
    width: maxX - minX + PADDING * 2,
    height: maxY - minY + PADDING * 2,
  };
}

function medianNearest(x: Float64Array, y: Float64Array): number {
  const distances: number[] = [];
  for (let i = 0; i < x.length; i += 1) {
    let nearest = Infinity;
    for (let j = 0; j < x.length; j += 1) {
      if (i === j) continue;
      nearest = Math.min(nearest, Math.hypot(x[i] - x[j], y[i] - y[j]));
    }
    if (Number.isFinite(nearest)) distances.push(nearest);
  }
  if (distances.length === 0) return 1;
  distances.sort((left, right) => left - right);
  return distances[Math.floor(distances.length / 2)];
}

function separateCards(x: Float64Array, y: Float64Array): void {
  const count = x.length;
  for (let pass = 0; pass < 48; pass += 1) {
    let moved = false;
    for (let i = 0; i < count; i += 1) {
      for (let j = i + 1; j < count; j += 1) {
        let dx = x[i] - x[j];
        let dy = y[i] - y[j];
        const absX = Math.abs(dx);
        const absY = Math.abs(dy);
        if (absX >= CARD_W || absY >= CARD_H) continue;
        if (absX < 1 && absY < 1) {
          dx = i < j ? -1 : 1;
          dy = ((i + j) % 2 === 0 ? 1 : -1) * 0.25;
        }
        const overlapX = CARD_W - Math.abs(dx);
        const overlapY = CARD_H - Math.abs(dy);
        if (overlapX <= overlapY) {
          const push = overlapX / 2 + 1;
          const sign = dx < 0 ? -1 : 1;
          x[i] += sign * push;
          x[j] -= sign * push;
        } else {
          const push = overlapY / 2 + 1;
          const sign = dy < 0 ? -1 : 1;
          y[i] += sign * push;
          y[j] -= sign * push;
        }
        moved = true;
      }
    }
    if (!moved) return;
  }
}
