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
      setErrorText("无法检测本机沙箱状态，请重试或先跳过。");
    }
  }, [onStatusChange]);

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
        const detail = "安装未完成，可能取消了管理员授权或被安全软件拦截，可重试或先跳过。";
        setErrorText(detail);
        message.error(detail);
      }
    } catch (error) {
      if (!mountedRef.current) return;
      clearNudgeTimers();
      console.error("sandbox installation failed:", error);
      setPhase("error");
      setProgress(64);
      const detail = "沙箱安装失败，请确认管理员权限后重试，或先跳过稍后配置。";
      setErrorText(detail);
      message.error(detail);
    } finally {
      installPendingRef.current = false;
    }
  }, [clearNudgeTimers, onStatusChange]);

  const busy = phase === "detecting" || phase === "installing";
  const boxName = status?.box_name || "DeepAgentStudio";

  const progressLabel =
    phase === "detecting" ? "正在检测本机沙箱环境…" :
    phase === "needs_install" ? "待安装内置 Sandboxie-Plus" :
    phase === "installing" ? "正在静默安装 Sandboxie-Plus…" :
    phase === "ready" ? "沙箱引擎已安装，后续由系统自动调用" :
    phase === "unsupported" ? "当前平台无需安装 Sandboxie-Plus" :
    phase === "unavailable" ? "未检测到内置沙箱安装包" :
    "沙箱安装未完成";

  const steps: StepperStep[] = phase === "unsupported"
    ? [{
        id: "detect",
        label: "检测沙箱环境",
        description: "Sandboxie-Plus 仅支持 Windows，当前系统将使用内置权限审批边界。",
      }]
    : [
        {
          id: "detect",
          label: "检测沙箱环境",
          busy: phase === "detecting",
          error: phase === "error" && !status ? errorText : undefined,
          description:
            phase === "detecting" ? "正在检查本机 Sandboxie-Plus 与内置安装包…" :
            phase === "ready" ? "已检测到可用的 Sandboxie-Plus 隔离引擎" :
            phase === "unavailable" ? "本机未安装，且当前构建未包含内置安装包" :
            "未检测到已安装引擎，已定位应用内置安装包",
        },
        {
          id: "install",
          label: "安装 Sandboxie-Plus 隔离引擎",
          busy: phase === "installing",
          error: phase === "error" && status ? errorText : undefined,
          description:
            phase === "ready" ? "安装已就绪，后续执行命令时由系统自动调用，无需手动操作" :
            phase === "installing" ? "正在静默部署隔离组件，若弹出系统授权（UAC）请点击允许…" :
            phase === "unavailable" ? "可先继续下一步，后续随时在系统设置中补装" :
            "仅首次需要安装，点击下方按钮开始静默部署",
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
    phase === "detecting" ? "检测中…" :
    phase === "installing" ? "安装中…" :
    phase === "needs_install" ? "一键安装沙箱" :
    phase === "error" ? (status ? "重试安装" : "重新检测") :
    phase === "unsupported" || phase === "unavailable" ? "继续下一步" :
    "下一步";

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
          label="沙箱安装进度"
          completeLabel="沙箱环境已就绪"
          steps={steps}
          current={stepperCurrent}
        />
        <div className="onboarding-sandbox-meta">
          <span>隔离盒：<code>{boxName}</code></span>
          <span>{phase === "unsupported" ? "使用内置审批边界" : "仅首次安装 · 后续自动调用"}</span>
        </div>
      </div>

      <footer className="onboarding-actions">
        <Button variant="secondary" className="onboarding-back" disabled={busy} onClick={onBack}>上一步</Button>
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
            暂不安装，稍后在设置中配置
          </Button>
        </div>
      )}
    </div>
  );
}
