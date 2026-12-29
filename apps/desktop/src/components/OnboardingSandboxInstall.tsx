import { useTranslation } from "react-i18next";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { AlertCircle, Check, LoaderCircle } from "lucide-react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import {
  initializePluginDependencies,
  isTauri,
  onboardingResources,
  runtimeInstall,
  runtimeProgressSubscribe,
} from "../api";
import type { OnboardingResource, SandboxStatus } from "../types";
import { Button } from "./arc/button/button";
import { Progress } from "./arc/progress/progress";
import { message } from "./message";

export type SandboxInstallPhase =
  | "detecting"
  | "needs_install"
  | "installing"
  | "ready"
  | "error"
  | "unavailable"
  | "unsupported";

export function phaseFromSandboxStatus(status: SandboxStatus): SandboxInstallPhase {
  if (!status.supported) return "unsupported";
  if (status.ready) return "ready";
  return "unavailable";
}

type ResourceState = OnboardingResource & {
  status: "pending" | "installing" | "ready" | "error";
  error?: string;
};

interface OnboardingSandboxInstallProps {
  status: SandboxStatus | null;
  onStatusChange: (status: SandboxStatus) => void;
  onNoResources: () => void;
  onPhaseChange: (phase: SandboxInstallPhase) => void;
  onBack: () => void;
  onNext: () => void;
  onSkip: () => void;
}

const ease = [0.22, 1, 0.36, 1] as const;

function resourceDescription(resource: ResourceState, t: (key: string) => string) {
  if (resource.error) return resource.error;
  if (resource.kind === "plugin") return t("onboarding.resourcePluginDescription");
  if (/node/i.test(resource.id)) return t("onboarding.resourceNodeDescription");
  if (/python/i.test(resource.id)) return t("onboarding.resourcePythonDescription");
  if (/java|jdk/i.test(resource.id)) return t("onboarding.resourceJavaDescription");
  return t("onboarding.resourceRuntimeDescription");
}

function resourceStatusLabel(resource: ResourceState, t: (key: string) => string) {
  if (resource.status === "pending") return t("onboarding.resourcePending");
  if (resource.status === "ready") return t("onboarding.resourceReady");
  if (resource.status === "installing") return t("onboarding.resourceInstallStatus");
  return t("onboarding.resourceError");
}

function ResourceMarker({ resource, index }: { resource: ResourceState; index: number }) {
  if (resource.status === "ready") return <Check aria-hidden="true" />;
  if (resource.status === "installing") return <LoaderCircle className="onboarding-resource-spinner" aria-hidden="true" />;
  if (resource.status === "error") return <AlertCircle aria-hidden="true" />;
  return <span aria-hidden="true">{index + 1}</span>;
}

function ResourceTimeline({ resources, t, reducedMotion }: { resources: ResourceState[]; t: (key: string) => string; reducedMotion: boolean }) {
  const viewportRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const active = viewport?.querySelector<HTMLElement>('[data-status="installing"], [data-status="error"]');
    if (!viewport || !active) return;
    const target = active.offsetTop - (viewport.clientHeight - active.offsetHeight) / 2;
    viewport.scrollTo({ top: Math.max(0, target), behavior: reducedMotion ? "auto" : "smooth" });
  }, [resources, reducedMotion]);

  return (
    <div ref={viewportRef} className="onboarding-resource-timeline" aria-label={t("onboarding.resourceTimeline")}>
      {resources.length === 0 ? null : (
        <ol className="onboarding-resource-timeline-list">
          <AnimatePresence initial={false} mode="popLayout">
            {resources.map((resource, index) => (
              <motion.li
                key={resource.id}
                layout
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: reducedMotion ? 0 : 0.24, ease }}
                className="onboarding-resource-timeline-item"
                data-status={resource.status}

                aria-current={resource.status === "installing" ? "step" : undefined}
              >
                {index < resources.length - 1 && (
                  <span className="onboarding-resource-connector" aria-hidden="true">
                    <motion.span
                      className="onboarding-resource-connector-fill"
                      animate={{ scaleY: resource.status === "ready" ? 1 : 0 }}
                      transition={{ duration: reducedMotion ? 0 : 0.28, ease }}
                    />
                  </span>
                )}
                <motion.span layout className="onboarding-resource-marker" aria-hidden="true">
                  <ResourceMarker resource={resource} index={index} />
                </motion.span>
                <div className="onboarding-resource-content">
                  <div className="onboarding-resource-heading">
                    <span className="onboarding-resource-title">{resource.name}</span>
                    {resource.version && (
                      <span className="onboarding-resource-version">{resource.version}</span>
                    )}
                  </div>
                  <AnimatePresence initial={false} mode="popLayout">
                    <motion.div
                      key={`${resource.id}:${resource.status}:${resource.error ?? ""}`}
                      className={resource.status === "error" ? "onboarding-resource-description onboarding-resource-error" : "onboarding-resource-description"}
                      initial={{ opacity: 0, y: 4, filter: "blur(3px)" }}
                      animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                      exit={{ opacity: 0, y: -4, filter: "blur(2px)" }}
                      transition={{ duration: reducedMotion ? 0 : 0.18, ease }}
                    >
                      {resourceDescription(resource, t)}
                    </motion.div>
                  </AnimatePresence>
                </div>
                <span className="onboarding-resource-status">{resourceStatusLabel(resource, t)}</span>
              </motion.li>
            ))}
          </AnimatePresence>
        </ol>
      )}
    </div>
  );
}

export function OnboardingSandboxInstall({ status, onStatusChange, onNoResources, onPhaseChange, onBack, onNext, onSkip }: OnboardingSandboxInstallProps) {
  const { t } = useTranslation();
  const reducedMotion = useReducedMotion() ?? false;
  const [phase, setPhase] = useState<SandboxInstallPhase>(() => status ? phaseFromSandboxStatus(status) : "detecting");
  const [resources, setResources] = useState<ResourceState[]>([]);
  const [progress, setProgress] = useState(() => status?.ready ? 100 : status?.supported === false ? 100 : 15);
  const [errorText, setErrorText] = useState("");
  const mountedRef = useRef(true);
  const installPendingRef = useRef(false);
  const onNoResourcesRef = useRef(onNoResources);
  useEffect(() => { onPhaseChange(phase); }, [onPhaseChange, phase]);

  useEffect(() => {
    onNoResourcesRef.current = onNoResources;
  }, [onNoResources]);

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  const runDetect = useCallback(async () => {
    if (installPendingRef.current) return;
    setPhase("detecting");
    setProgress(18);
    setErrorText("");
    setResources([]);
    if (!isTauri()) {
      setPhase("unsupported");
      setProgress(100);
      return;
    }
    try {
      const result = await onboardingResources();
      if (!mountedRef.current) return;
      onStatusChange(result.sandbox);
      const nextResources = result.resources.map(resource => ({ ...resource, status: "pending" as const }));
      setResources(nextResources);
      const sandboxReady = result.sandbox.supported && result.sandbox.ready;
      if (!nextResources.length && sandboxReady) {
        setPhase("ready");
        setProgress(100);
      } else if (nextResources.length) {
        setPhase("needs_install");
        setProgress(30);
      } else {
        setPhase(result.sandbox.supported ? "unavailable" : "unsupported");
        setProgress(100);
      }
      if (!nextResources.length && sandboxReady) onNoResourcesRef.current?.();
    } catch (error) {
      if (!mountedRef.current) return;
      console.error("onboarding resource detection failed:", error);
      setPhase("error");
      setProgress(25);
      setErrorText(t("onboarding.checkError"));
    }
  }, [onStatusChange, t]);

  useEffect(() => {
    void runDetect();
  }, [runDetect]);

  const updateResource = useCallback((id: string, update: Partial<ResourceState>) => {
    setResources(items => items.map(item => item.id === id ? { ...item, ...update } : item));
  }, []);

  const runInstall = useCallback(async () => {
    if (installPendingRef.current) return;
    const pending = resources.filter(resource => resource.status !== "ready");
    if (!pending.length) {
      setPhase("ready");
      setProgress(100);
      return;
    }
    installPendingRef.current = true;
    setPhase("installing");
    setErrorText("");
    const total = resources.length;
    // Detection accounts for the first 30%. A retry continues after completed downloads.
    const percent = (done: number) => 30 + Math.round((total - pending.length + done) / total * 70);
    let current: ResourceState | undefined;
    try {
      for (let index = 0; index < pending.length; index += 1) {
        current = pending[index];
        updateResource(current.id, { status: "installing", error: undefined });
        setProgress(percent(index));
        if (current.kind === "plugin") {
          await initializePluginDependencies(current.id);
        } else {
          if (!current.runtime_id) throw new Error(t("onboarding.incomplete"));
          const stopProgress = await runtimeProgressSubscribe(current.runtime_id, payload => {
            if (!mountedRef.current || !payload.total) return;
            const fraction = Math.max(0, Math.min(1, payload.downloaded / payload.total));
            setProgress(Math.min(99, percent(index + fraction)));
          });
          try {
            await runtimeInstall(current.runtime_id);
          } finally {
            stopProgress();
          }
        }
        if (!mountedRef.current) return;
        updateResource(current.id, { status: "ready" });
        setProgress(percent(index + 1));
      }
      if (!mountedRef.current) return;
      setPhase("ready");
      setProgress(100);
    } catch (error) {
      if (!mountedRef.current) return;
      const detail = (error instanceof Error ? error.message : typeof error === "string" ? error : "") || t("onboarding.installFailed");
      if (current) updateResource(current.id, { status: "error", error: detail });
      setPhase("error");
      setErrorText(detail);
      message.error(detail);
    } finally {
      installPendingRef.current = false;
    }
  }, [resources, t, updateResource]);

  const showSkip = phase === "needs_install" || phase === "error";
  const current = resources.find(resource => resource.status === "installing");
  const busy = phase === "detecting" || phase === "installing";
  const boxName = status?.backend || "windows_mxc";
  const progressLabel =
    phase === "detecting" ? t("onboarding.detectingResources") :
    phase === "needs_install" ? t("onboarding.resourceCount", { count: resources.length }) :
    current ? t("onboarding.resourceRunning", { name: current.name }) :
    phase === "ready" ? t("onboarding.resourceInitReady") :
    phase === "unsupported" ? t("onboarding.sandboxUnsupported") :
    phase === "unavailable" ? (status?.checking ? t("onboarding.sandboxChecking") : t("onboarding.sandboxUnavailable")) :
    resources.length ? t("onboarding.resourceInterrupted") : errorText;

  const primaryLabel =
    phase === "detecting" ? t("onboarding.detectBusy") :
    phase === "installing" ? t("onboarding.installBusy") :
    phase === "needs_install" ? t("onboarding.installResources") :
    phase === "error" ? (resources.length ? t("onboarding.retryInstall") : t("onboarding.retryCheck")) :
    phase === "unavailable" && status?.checking ? t("onboarding.retryCheck") :
    phase === "unsupported" || phase === "unavailable" ? t("onboarding.continue") :
    t("onboarding.next");

  const handlePrimary = () => {
    if (phase === "error" && !resources.length) {
      void runDetect();
    } else if (phase === "needs_install" || phase === "error") {
      if (phase === "error") setResources(items => items.map(item => item.status === "error" ? { ...item, status: "pending", error: undefined } : item));
      void runInstall();
    } else if (phase === "unavailable" && status?.checking) {
      void runDetect();
    } else if (phase !== "detecting") {
      onNext();
    }
  };

  return (
    <div className="onboarding-sandbox-step">
      <div className="onboarding-sandbox-card">
        <Progress value={progress} label={progressLabel} showValue indeterminate={phase === "detecting"} tone={phase === "error" ? "error" : "default"} />
        <ResourceTimeline resources={resources} t={t} reducedMotion={reducedMotion} />
        {status && !status.ready && (
          <div className="onboarding-sandbox-status" role="status" data-checking={status.checking ? "true" : "false"}>
            <AlertCircle aria-hidden="true" />
            <div>
              <strong>{status.checking ? t("onboarding.sandboxChecking") : t("onboarding.sandboxUnavailable")}</strong>
              {status.message && <span>{status.message}</span>}
            </div>
          </div>
        )}
        <div className="onboarding-sandbox-meta">
          <span>{t("onboarding.sandboxBackend")}<code>{boxName}</code></span>
          <span>{status?.ready ? t("onboarding.sandboxBundled") : status?.checking ? t("onboarding.sandboxChecking") : t("onboarding.sandboxUnavailable")}</span>
        </div>
      </div>

      <footer className="onboarding-actions">
        <Button variant="secondary" className="onboarding-back" disabled={busy} onClick={onBack}>{t("onboarding.back")}</Button>
        {showSkip && (
          <Button type="button" variant="secondary" className="onboarding-sandbox-skip" animateLabel={false} onClick={onSkip}>
            {t("onboarding.skip")}
          </Button>
        )}
        <Button
          className="onboarding-primary flex-1"
          disabled={busy}
          aria-busy={busy}
          onClick={handlePrimary}
        >
          {busy && <LoaderCircle className="h-4 w-4 motion-safe:animate-spin" aria-hidden="true" />}
          {primaryLabel}
        </Button>
      </footer>

    </div>
  );
}
