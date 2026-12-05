import type { Character } from "./api";

export const idleDelay = (random = Math.random()) => Math.round(45_000 + random * 45_000);

export function availableActionGroups(character: Character) {
  return (character.groups ?? []).map(group => ({ ...group,
    actions: [...new Set(group.actions)].filter(name => character.actions[name]),
  })).filter(group => group.actions.length);
}

export function chooseIdleAction(character: Character, previous?: string, random = Math.random()) {
  const available = availableActionGroups(character).flatMap(group =>
    group.weight && group.weight > 0 ? group.actions.map(name => ({ name, weight: group.weight! / group.actions.length })) : []);
  const different = available.filter(({ name }) => name !== previous);
  const pool = different.length ? different : available;
  let pick = random * pool.reduce((sum, { weight }) => sum + weight, 0);
  for (const { name, weight } of pool) {
    pick -= weight;
    if (pick < 0) return name;
  }
  return pool[pool.length - 1]?.name;
}
