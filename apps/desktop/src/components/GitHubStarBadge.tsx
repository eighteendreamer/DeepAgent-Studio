import { Star } from "lucide-react";
import { GitHubMark } from "./GitHubMark";
import { useCallback, useEffect, useRef, useState } from "react";

import { message } from "./message";
import { HoverInfo } from "./ui/HoverInfo";
import { Button } from "./shadcn/button";
import { openExternalUrl } from "../api";
import { useTranslation } from "react-i18next";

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
    if (signal.aborted) throw new Error("GitHub Star request cancelled");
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
        throw new Error("GitHub returned an invalid star count");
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

  throw lastError instanceof Error ? lastError : new Error("Unable to read GitHub star count");
}

function formatStars(stars: number) {
  return stars.toLocaleString("zh-CN");
}

export function GitHubStarBadge() {
  const { t } = useTranslation();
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
      if (showNotice) message.success(t("githubStar.updated", { count: nextStars.toLocaleString() }));
    } catch (error) {
      if (controller.signal.aborted) return;
      setStars(null);
      if (showNotice) message.error(t("githubStar.readFailed", { error: String(error) }));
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
    <div className="flex items-center gap-1">
      <HoverInfo content={t("githubStar.openRepository")} side="bottom">
        <Button type="button" variant="ghost" size="icon"
          className="app-titlebar-github"
          aria-label={t("githubStar.openRepository")}
          onClick={() => void openExternalUrl(`https://github.com/${REPOSITORY}`).catch(error => message.error(t("githubStar.openFailed", { error: String(error) })))}>
          <GitHubMark />
        </Button>
      </HoverInfo>
      <HoverInfo content={t("githubStar.refreshStars")} side="bottom">
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="app-titlebar-github app-titlebar-stars gap-1 text-[13px]"
          aria-label={t("githubStar.refreshStarsWithCount", { count: stars.toLocaleString() })}
          disabled={refreshing}
          onClick={() => void refresh(true)}
        >
          <Star className="text-amber-500" aria-hidden="true" />
          <span>{formatStars(stars)}</span>
        </Button>
      </HoverInfo>
    </div>
  );
}
