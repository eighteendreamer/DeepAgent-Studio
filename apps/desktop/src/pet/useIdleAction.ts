import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { petRoam, type Character } from "./api";
import { chooseIdleAction, idleDelay } from "./idle-actions";

type IdleAction = { name: string; moving: boolean };

export function useIdleAction(character: Character | undefined, eligible: boolean, report: (error: unknown) => void) {
  const [name, setName] = useState<string>();
  const current = useRef<IdleAction>(undefined);
  const previous = useRef<string>(undefined);

  const cancel = useCallback(() => {
    const active = current.current;
    current.current = undefined;
    if (active?.moving) void petRoam(null).catch(report);
  }, [report]);

  const stop = useCallback(() => {
    cancel();
    setName(undefined);
  }, [cancel]);

  useLayoutEffect(() => {
    previous.current = undefined;
    stop();
  }, [character?.id, stop]);

  useLayoutEffect(() => {
    if (!eligible) stop();
  }, [eligible, stop]);

  useLayoutEffect(() => {
    if (!eligible || !character || name) return;
    const timer = window.setTimeout(() => {
      const name = chooseIdleAction(character, previous.current);
      if (!name) return;
      const next = { name, moving: false };
      previous.current = name;
      current.current = next;
      setName(name);
    }, idleDelay());
    return () => window.clearTimeout(timer);
  }, [name, eligible, character]);

  useLayoutEffect(() => () => cancel(), [cancel]);

  const onPlaying = (video: HTMLVideoElement, actionName: string) => {
    const action = current.current;
    if (!eligible || !action || action.moving || action.name !== actionName || !character?.actions[actionName]?.movement) return;
    if (!Number.isFinite(video.duration)) { stop(); return; }
    action.moving = true;
    void petRoam({ characterId: character.id, actionName, preferRight: Math.random() < 0.5, durationMs: Math.round(video.duration * 1000) }).then(right => {
      if (current.current !== action) return;
      if (right === null) stop();
      else video.style.transform = right ? "scaleX(-1)" : "";
    }).catch(error => {
      if (current.current === action) stop();
      report(error);
    });
  };

  return { name: eligible ? name : undefined, onPlaying, stop };
}
