import { useEffect, useRef, useState } from "react";
import { petAsset, resolveAction, type Character } from "./api";
import "./player.css";

interface Props {
  character: Character;
  root: string;
  state: string;
  actionName?: string;
  variant: number;
  active: boolean;
  smooth?: boolean;
  onReady: () => void;
  onPlaying?: (video: HTMLVideoElement, actionName: string) => void;
  onEnded: () => void;
  onFailure: (error: string) => void;
  onPresented?: (character: Character) => void;
}

export function PetPlayer({ character, root, state, actionName, variant, active, smooth = false, onReady, onPlaying, onEnded, onFailure, onPresented }: Props) {
  const first = useRef<HTMLVideoElement>(null);
  const second = useRef<HTMLVideoElement>(null);
  const front = useRef<HTMLVideoElement | null>(null);
  const requestedVideo = useRef<HTMLVideoElement | null>(null);
  const [showPoster, setShowPoster] = useState(true);
  const callbacks = useRef({ onReady, onPlaying, onEnded, onFailure, onPresented });
  callbacks.current = { onReady, onPlaying, onEnded, onFailure, onPresented };

  useEffect(() => {
    const slots = [first.current, second.current];
    return () => { for (const video of slots) video?.pause(); };
  }, []);

  useEffect(() => {
    const slots = [first.current, second.current];
    requestedVideo.current = null;
    if (!active) {
      for (const slot of slots) slot?.pause();
      return;
    }
    const video = slots.find(slot => slot && slot !== front.current && slot.paused)
      ?? slots.find(slot => slot && slot !== front.current);
    if (!video) return;
    let outdated = false;
    let expectedPath = "";
    let frameHandle: number | undefined;
    let failed: string | undefined;
    const selected = actionName ? character.actions[actionName] : undefined;
    let action = actionName && selected
      ? { name: actionName, file: selected.file, loop: false }
      : resolveAction(character, state, variant);

    const poster = (reason: string) => {
      // Retain the previous decoded frame if a newly selected pet fails to load.
      // A collection cover is never a video loading frame.
      if (!front.current) setShowPoster(true);
      callbacks.current.onFailure(reason);
      callbacks.current.onReady();
      callbacks.current.onEnded();
    };
    const play = () => {
      if (!action) { poster("No playable animation in the pet catalog"); return; }
      const path = petAsset(root, action.file);
      if (!actionName && front.current?.src === new URL(path, document.baseURI).href && !front.current.ended) {
        const current = front.current;
        requestedVideo.current = current;
        current.loop = action.loop;
        callbacks.current.onPresented?.(character);
        void current.play().catch(() => { if (!outdated) loadVideo(path); });
        return;
      }
      loadVideo(path);
    };
    const loadVideo = (path: string) => {
      requestedVideo.current = video;
      expectedPath = new URL(path, document.baseURI).href;
      video.loop = Boolean(action?.loop);
      video.style.transition = "none";
      video.style.opacity = "0";
      video.style.transform = "";
      video.src = path;
      video.load();
      void video.play().catch(reason => {
        if (!outdated && !video.error) fallback(String(reason));
      });
    };
    const fallback = (error: string) => {
      if (actionName) {
        callbacks.current.onFailure(`${actionName}: ${error}`);
        callbacks.current.onEnded();
        return;
      }
      if (!action || failed) { poster(error); return; }
      failed = action.name;
      callbacks.current.onFailure(`${failed}: ${error}`);
      action = resolveAction(character, character.states[state]?.fallback ?? "idle", 0, failed);
      play();
    };
    const present = () => {
      frameHandle = undefined;
      if (outdated || video.currentSrc !== expectedPath || video.readyState < 2) return;
      if (front.current && front.current !== video) {
        front.current.style.opacity = "0";
        front.current.pause();
      }
      front.current = video;
      video.style.transition = "";
      video.style.opacity = "1";
      setShowPoster(false);
      callbacks.current.onReady();
      callbacks.current.onPresented?.(character);
      if (action) callbacks.current.onPlaying?.(video, action.name);
    };
    const playing = () => {
      if (outdated || video.currentSrc !== expectedPath || video.readyState < 2) return;
      // Hidden native pet windows must report ready before they can be shown.
      // The visible settings preview can wait for its first composited frame.
      if (smooth && typeof video.requestVideoFrameCallback === "function") {
        if (frameHandle === undefined) frameHandle = video.requestVideoFrameCallback(present);
      } else present();
    };
    const error = () => { if (!outdated) fallback(video.error?.message || "Video could not be decoded"); };
    video.addEventListener("playing", playing);
    video.addEventListener("error", error);
    play();
    return () => {
      outdated = true;
      if (frameHandle !== undefined) video.cancelVideoFrameCallback(frameHandle);
      video.removeEventListener("playing", playing);
      video.removeEventListener("error", error);
      if (front.current !== video) {
        video.style.transition = "none";
        video.style.opacity = "0";
        video.pause();
      }
    };
  }, [active, character, root, state, actionName, variant, smooth]);

  const ended = (event: React.SyntheticEvent<HTMLVideoElement>) => {
    if (event.currentTarget === front.current && event.currentTarget === requestedVideo.current) callbacks.current.onEnded();
  };
  return <>
    {showPoster && <img src={petAsset(root, character.poster ?? character.thumbnail)} alt="" className="pet-poster" data-framed={Boolean(character.poster)} draggable={false} />}
    <video ref={first} muted playsInline className={`pet-video${smooth ? " pet-video-smooth" : ""}`} onEnded={ended} />
    <video ref={second} muted playsInline className={`pet-video${smooth ? " pet-video-smooth" : ""}`} onEnded={ended} />
  </>;
}
