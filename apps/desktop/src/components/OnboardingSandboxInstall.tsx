import { useTranslation } from "react-i18next";
import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { isTauri, sandboxieInstall, sandboxieStatus } from "../api";
import type { SandboxieStatus } from "../types";
import { Button } from "./arc/button/button";
import { Progress } from "./arc/progress/progress";
import { Stepper, type StepperStep } from "./arc/stepper/stepper";
import { message } from "./message";

export type SandboxInstallPhase =
  | "detecting"
  | "needs_install"
  | "installing"
  | "ready"
  | "error"
  | "unavailable"
  | "unsupported";

export function phaseFromSandboxStatus(status: SandboxieStatus): SandboxInstallPhase {
  if (!status.supported) return "unsupported";
  if (status.ready) return "ready";
  if (status.bundled_installer) return "needs_install";
  return "unavailable";
}

interface OnboardingSandboxInstallProps {
  status: SandboxieStatus | null;
  onStatusChange: (status: SandboxieStatus) => void;
  onBack: () => void;
  onNext: () => void;
  onSkip: () => void;
}

export function OnboardingSandboxInstall({
  status,
  onStatusChange,
  onBack,
  onNext,
  onSkip,
}: OnboardingSandboxInstallProps) {
  const { t } = useTranslation();
  const [phase, setPhase] = useState<SandboxInstallPhase>(() =>
    status ? phaseFromSandboxStatus(status) : "detecting",
  );
  const [progress, setProgress] = useState(() => {
    if (!status) return 15;
    const initial = phaseFromSandboxStatus(status);
    if (initial === "ready" || initial === "unsupported") return 100;
    if (initial === "unavailable") return 50;
    return 35;
  });
  const [errorText, setErrorText] = useState("");
  const mountedRef = useRef(true);
  const installPendingRef = useRef(false);
  const nudgeTimersRef = useRef<ReturnType<typeof setTimeout>[]>([]);

  const clearNudgeTimers = useCallback(() => {
    nudgeTimersRef.current.forEach(clearTimeout);
    nudgeTimersRef.current = [];
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      clearNudgeTimers();
    };
  }, [clearNudgeTimers]);

  const runDetect = useCallback(async () => {
    if (installPendingRef.current) return;
    setPhase("detecting");
    setProgress(18);
    setErrorText("");
    if (!isTauri()) {
      setPhase("unsupported");
      setProgress(100);
      return;
    }
    try {
      const next = await sandboxieStatus();
      if (!mountedRef.current) return;
      onStatusChange(next);
      const nextPhase = phaseFromSandboxStatus(next);
      setPhase(nextPhase);
      setProgress(nextPhase === "ready" || nextPhase === "unsupported" ? 100 : nextPhase === "unavailable" ? 50 : 35);
    } catch (error) {
      if (!mountedRef.current) return;
      console.error("sandbox status check failed:", error);
      setPhase("error");
      setProgress(25);
      setErrorText(t("onboarding.checkError"));
    }
  }, [onStatusChange, t]);

  useEffect(() => {
    if (!status) {
      void runDetect();
    }
  }, [runDetect, status]);

  const runInstall = useCallback(async () => {
    if (installPendingRef.current) return;
    if (!isTauri()) {
      setPhase("unsupported");
      setProgress(100);
      return;
    }
    installPendingRef.current = true;
    clearNudgeTimers();
    setPhase("installing");
    setProgress(52);
    setErrorText("");
    // Provide smooth progress milestones while the silent Windows installer runs.
    nudgeTimersRef.current.push(
      setTimeout(() => { if (mountedRef.current && installPendingRef.current) setProgress(72); }, 900),
      setTimeout(() => { if (mountedRef.current && installPendingRef.current) setProgress(86); }, 2800),
    );
    try {
      const next = await sandboxieInstall();
      if (!mountedRef.current) return;
      clearNudgeTimers();
      onStatusChange(next);
      if (next.ready) {
        setPhase("ready");
        setProgress(100);
      } else {
        setPhase("error");
        setProgress(64);
        const detail = t("onboarding.incomplete");
        setErrorText(detail);
        message.error(detail);
      }
    } catch (error) {
      if (!mountedRef.current) return;
      clearNudgeTimers();
      console.error("sandbox installation failed:", error);
      setPhase("error");
      setProgress(64);
      const detail = t("onboarding.installFailed");
      setErrorText(detail);
      message.error(detail);
    } finally {
      installPendingRef.current = false;
    }
  }, [clearNudgeTimers, onStatusChange, t]);

  const busy = phase === "detecting" || phase === "installing";
  const boxName = status?.box_name || "DeepAgentStudio";

  const progressLabel =
    phase === "detecting" ? t("onboarding.detecting") :
    phase === "needs_install" ? t("onboarding.needsInstall") :
    phase === "installing" ? t("onboarding.installing") :
    phase === "ready" ? t("onboarding.ready") :
    phase === "unsupported" ? t("onboarding.unsupported") :
    phase === "unavailable" ? t("onboarding.unavailable") :
    t("onboarding.unfinished");

  const steps: StepperStep[] = phase === "unsupported"
    ? [{
        id: "detect",
        label: t("onboarding.check"),
        description: t("onboarding.platform"),
      }]
    : [
        {
          id: "detect",
          label: t("onboarding.check"),
          busy: phase === "detecting",
          error: phase === "error" && !status ? errorText : undefined,
          description:
            phase === "detecting" ? t("onboarding.checking") :
            phase === "ready" ? t("onboarding.found") :
            phase === "unavailable" ? t("onboarding.missing") :
            t("onboarding.available"),
        },
        {
          id: "install",
          label: t("onboarding.installEngine"),
          busy: phase === "installing",
          error: phase === "error" && status ? errorText : undefined,
          description:
            phase === "ready" ? t("onboarding.automatic") :
            phase === "installing" ? t("onboarding.deploying") :
            phase === "unavailable" ? t("onboarding.later") :
            t("onboarding.once"),
        },
      ];

  const stepperCurrent =
    phase === "detecting" || (phase === "error" && !status) ? 0 :
    phase === "ready" || phase === "unsupported" ? steps.length :
    1;

  const showSkip = phase === "needs_install" || phase === "error";

  const handlePrimary = () => {
    if (phase === "needs_install") {
      void runInstall();
    } else if (phase === "error") {
      if (!status) void runDetect();
      else void runInstall();
    } else {
      onNext();
    }
  };

  const primaryLabel =
    phase === "detecting" ? t("onboarding.detectBusy") :
    phase === "installing" ? t("onboarding.installBusy") :
    phase === "needs_install" ? t("onboarding.installNow") :
    phase === "error" ? (status ? t("onboarding.retryInstall") : t("onboarding.retryCheck")) :
    phase === "unsupported" || phase === "unavailable" ? t("onboarding.continue") :
    t("onboarding.next");

  return (
    <div className="onboarding-sandbox-step">
      <div className="onboarding-sandbox-card">
        <Progress
          value={progress}
          label={progressLabel}
          showValue
          indeterminate={busy}
          tone={phase === "error" ? "error" : "default"}
        />
        <Stepper
          orientation="vertical"
          label={t("onboarding.progress")}
          completeLabel={t("onboarding.installed")}
          steps={steps}
          current={stepperCurrent}
        />
        <div className="onboarding-sandbox-meta">
          <span>{t("onboarding.box")}<code>{boxName}</code></span>
          <span>{phase === "unsupported" ? t("onboarding.builtin") : t("onboarding.installOnce")}</span>
        </div>
      </div>

      <footer className="onboarding-actions">
        <Button variant="secondary" className="onboarding-back" disabled={busy} onClick={onBack}>{t("onboarding.back")}</Button>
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

      {showSkip && (
        <div className="onboarding-sandbox-skip">
          <Button type="button" variant="ghost" animateLabel={false} disabled={busy} onClick={onSkip}>
            {t("onboarding.skip")}
          </Button>
        </div>
      )}
    </div>
  );
}
