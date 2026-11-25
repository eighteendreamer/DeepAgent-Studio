import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { useCallback, useEffect, useRef, useState } from "react";

import { message } from "./message";
import { HoverInfo } from "./ui/HoverInfo";
import { Button } from "./shadcn/button";
import { openExternalUrl } from "../api";

const REPOSITORY = "eighteendreamer/DeepAgent-Studio";
const STAR_ENDPOINTS = [
  `https://gh-proxy.com/https://api.github.com/repos/${REPOSITORY}`,
  `https://api.github.com/repos/${REPOSITORY}`,
] as const;
const REQUEST_TIMEOUT_MS = 6000;

type RepositoryResponse = { stargazers_count?: unknown };

async function requestStars(signal: AbortSignal): Promise<number> {
  let lastError: unknown = null;

  for (const endpoint of STAR_ENDPOINTS) {
    if (signal.aborted) throw new Error("GitHub Star 请求已取消");
    const attempt = new AbortController();
    const abort = () => attempt.abort();
    signal.addEventListener("abort", abort, { once: true });
    const timer = setTimeout(abort, REQUEST_TIMEOUT_MS);
    try {
      const response = await fetch(endpoint, {
        signal: attempt.signal,
        cache: "no-store",
        credentials: "omit",
        headers: {
          Accept: "application/vnd.github+json",
        },
      });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const payload = (await response.json()) as RepositoryResponse;
      const stars = payload.stargazers_count;
      if (typeof stars !== "number" || !Number.isSafeInteger(stars) || stars < 0) {
        throw new Error("GitHub 返回了无效的 star 数");
      }
      return stars;
    } catch (error) {
      if (signal.aborted) throw error;
      lastError = error;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener("abort", abort);
    }
  }

  throw lastError instanceof Error ? lastError : new Error("无法读取 GitHub star 数");
}

function formatStars(stars: number) {
  return stars.toLocaleString("zh-CN");
}

export function GitHubStarBadge() {
  const [stars, setStars] = useState<number | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const requestRef = useRef<AbortController | null>(null);

  const refresh = useCallback(async (showNotice: boolean) => {
    requestRef.current?.abort();
    const controller = new AbortController();
    requestRef.current = controller;
    setRefreshing(true);

    try {
      const nextStars = await requestStars(controller.signal);
      if (controller.signal.aborted) return;
      setStars(nextStars);
      if (showNotice) message.success(`GitHub Star 已更新：${nextStars.toLocaleString("zh-CN")}`);
    } catch (error) {
      if (controller.signal.aborted) return;
      setStars(null);
      if (showNotice) message.error(`读取 GitHub Star 失败：${String(error)}`);
    } finally {
      if (!controller.signal.aborted) setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void refresh(false);
    return () => requestRef.current?.abort();
  }, [refresh]);

  if (stars === null) return null;

  return (
    <div className="flex items-center gap-0.5">
      <HoverInfo content="GitHub，打开代码仓库" side="bottom">
        <Button type="button" variant="ghost" size="icon"
          className="app-titlebar-github w-7 text-text-secondary hover:bg-sidebar-highlight hover:text-text-base"
          aria-label="打开 GitHub 代码仓库"
          onClick={() => void openExternalUrl(`https://github.com/${REPOSITORY}`).catch(error => message.error(`打开 GitHub 仓库失败：${String(error)}`))}>
          <FontAwesomeIcon icon={["fab", "github"]} className="text-[15px]" aria-hidden="true" />
        </Button>
      </HoverInfo>
      <HoverInfo content="Star 数量，点击刷新" side="bottom">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="app-titlebar-github gap-1.5 px-2 text-[12px] text-text-secondary hover:bg-sidebar-highlight hover:text-text-base"
          aria-label={`GitHub Star ${stars.toLocaleString("zh-CN")}，点击刷新`}
          disabled={refreshing}
          onClick={() => void refresh(true)}
        >
          <FontAwesomeIcon icon={["fas", "star"]} className="text-[10px] text-amber-500" aria-hidden="true" />
          <span>{formatStars(stars)}</span>
        </Button>
      </HoverInfo>
    </div>
  );
}
