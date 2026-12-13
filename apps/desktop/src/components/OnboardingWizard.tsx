import { useEffect, useRef, useState } from "react";
import { continuousRadius, CORNER_CURVATURE } from "../theme/continuousCorners";
import { Check, Eye, EyeOff, FolderOpen, Globe, LoaderCircle, Lock, LockOpen, MessagesSquare, Monitor, Moon, Package, Shield, SlidersHorizontal, Sun, Terminal } from "lucide-react";
import { AnimatePresence, motion, useAnimationControls, useReducedMotion } from "framer-motion";
import { getWelcomeName, isTauri, setSandboxMode, setWelcomeName as persistWelcomeName, type SandboxMode } from "../api";
import type { SandboxieStatus } from "../types";
import { connectHarnessProvider, listHarnessProviders, type HarnessProviderView } from "../harnessModelsApi";
import { message } from "./message";
import { useTranslation } from "react-i18next";
import { useThemeContext } from "../theme/ThemeProvider";
import { useThemeSweep } from "./liquid-glass/use-theme-sweep";
import { startOnboardingEntrance, type OnboardingEntrance } from "./onboardingEntrance";
import { ONBOARDING_EASE, OnboardingChoices, OnboardingPanel } from "./onboardingMotion";
import { OnboardingBanner } from "./OnboardingBanner";
import { OnboardingProviderSheet } from "./OnboardingProviderSheet";
import { OnboardingSandboxInstall } from "./OnboardingSandboxInstall";
import "./OnboardingWizard.css";
import { Button } from "./arc/button/button";
import { Input } from "./arc/input/input";
import { DropdownMenu } from "./arc/dropdown-menu/dropdown-menu";

const STEPS = [
  { title: "连接你的 API", description: "", icon: Lock },
  { title: "选择系统主题", description: "自定义界面的外观", icon: Monitor },
  { title: "选择语言", description: "请选择你熟悉的系统语言", icon: Globe },
  { title: "沙箱安装", description: "首次使用前安装隔离引擎，安装后由系统自动调用。", icon: Package },
  { title: "沙箱权限", description: "设置工具最多可以访问和修改哪里", icon: Shield },
  { title: "工作模式", description: "选择适合你的工作方式", icon: SlidersHorizontal },
] as const;

const SUPPORTED_LANGUAGES = [
  { id: "zh", label: "中文 (简体)" },
  { id: "en", label: "English" },
  { id: "zh-TW", label: "中文 (繁體 - 台湾)" },
  { id: "zh-HK", label: "中文 (繁體 - 香港)" },
  { id: "ja", label: "日本語" },
  { id: "sq", label: "Shqip (Albanian)" },
  { id: "is", label: "Íslenska (Icelandic)" },
  { id: "ka", label: "ქართული (Georgian)" },
  { id: "mk", label: "Македонски (Macedonian)" },
  { id: "mn", label: "Монгол (Mongolian)" },
  { id: "my", label: "မြန်မာ (Burmese)" },
  { id: "so", label: "Soomaali (Somali)" },
  { id: "hy", label: "Հայերեն (Armenian)" },
];

export function OnboardingWizard({ onComplete }: { onComplete: () => void }) {
  const [step, setStep] = useState(0);
  const [direction, setDirection] = useState(1);
  const [moving, setMoving] = useState(false);
  const movingRef = useRef(false);
  const [apiKey, setApiKey] = useState("");
  const [providers, setProviders] = useState<HarnessProviderView[]>([]);
  const [providerId, setProviderId] = useState("");
  const [keyVisible, setKeyVisible] = useState(false);
  const [connectState, setConnectState] = useState<"idle" | "connecting" | "success" | "error">("idle");
  const [connectError, setConnectError] = useState("");
  const [isConnecting, setIsConnecting] = useState(false);
  const connectPendingRef = useRef(false);
  const connectTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const connectAnimation = useAnimationControls();
  const reducedMotion = useReducedMotion();
  const [isFinishing, setIsFinishing] = useState(false);
  const [finishError, setFinishError] = useState("");
  const finishPendingRef = useRef(false);
  const entranceRef = useRef<OnboardingEntrance | null>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const welcomeRef = useRef<HTMLDivElement>(null);
  const pointRef = useRef<HTMLDivElement>(null);
  const leftDoorRef = useRef<HTMLDivElement>(null);
  const rightDoorRef = useRef<HTMLDivElement>(null);
  const leftSeamRef = useRef<HTMLDivElement>(null);
  const rightSeamRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const finishButtonRef = useRef<HTMLButtonElement>(null);
  const { t, i18n } = useTranslation();
  const { activeIsDark, state: { mode }, setMode } = useThemeContext();
  const selectTheme = useThemeSweep(mode, setMode);
  const [language, setLanguage] = useState(() => SUPPORTED_LANGUAGES.some(item => item.id === i18n.language) ? i18n.language : "zh");
  const [workMode, setWorkMode] = useState<"code" | "daily">("code");
  const [sandboxMode, setSandboxModeState] = useState<SandboxMode>("workspace_write");
  const [sandboxStatus, setSandboxStatus] = useState<SandboxieStatus | null>(null);
  const [welcomeName, setWelcomeName] = useState(() => localStorage.getItem("userName")?.trim() || "");

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      finishPendingRef.current = false;
      if (connectTimerRef.current !== null) {
        clearTimeout(connectTimerRef.current);
        connectTimerRef.current = null;
      }
      entranceRef.current?.cancel();
      connectAnimation.stop();
    };
  }, [connectAnimation]);

  useEffect(() => {
    if (!isFinishing && finishError) finishButtonRef.current?.focus();
  }, [finishError, isFinishing]);

  useEffect(() => {
    let active = true;
    const legacyName = localStorage.getItem("userName")?.trim() || "";
    getWelcomeName()
      .then(async storedName => {
        if (!active) return;
        const databaseName = storedName.trim();
        if (databaseName) {
          setWelcomeName(databaseName);
          if (isTauri()) localStorage.removeItem("userName");
          return;
        }
        if (legacyName) {
          try {
            const migratedName = await persistWelcomeName(legacyName);
            if (!active) return;
            setWelcomeName(migratedName);
            if (isTauri()) localStorage.removeItem("userName");
          } catch (error) {
            console.error("failed to migrate welcome name:", error);
          }
        }
      })
      .catch(error => console.error("failed to load welcome name:", error));
    return () => { active = false; };
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    listHarnessProviders().then(result => {
      if (!active) return;
      const enabled = result.filter(provider => provider.enabled);
      setProviders(enabled);
      setProviderId((enabled.find(provider => provider.id === "deepseek") ?? enabled[0])?.id ?? "");
      if (!enabled.length) message.error("没有可连接的供应商。");
    }).catch(error => {
      if (!active) return;
      console.error("onboarding providers could not load:", error);
      message.error("无法加载供应商，请重启应用后重试。");
    });
    return () => { active = false; };
  }, []);

  const waitConnectMotion = (ms: number) => {
    if (reducedMotion || ms <= 0) return Promise.resolve();
    return new Promise<void>(resolve => {
      if (connectTimerRef.current !== null) clearTimeout(connectTimerRef.current);
      const timer = setTimeout(() => {
        if (connectTimerRef.current === timer) connectTimerRef.current = null;
        resolve();
      }, ms);
      connectTimerRef.current = timer;
    });
  };

  const goToStep = (next: number) => {
    if (movingRef.current || finishPendingRef.current || next < 0 || next >= STEPS.length) return;
    if (next === 0) {
      setConnectState("idle");
      connectAnimation.set("expanded");
    }
    movingRef.current = true;
    setMoving(true);
    setDirection(next > step ? 1 : -1);
    setStep(next);
  };

  const applyProvider = (provider: HarnessProviderView, key: string) => {
    setApiKey(key);
    setKeyVisible(false);
    setProviders(items => items.some(item => item.id === provider.id)
      ? items.map(item => item.id === provider.id ? provider : item)
      : [...items, provider]);
    setProviderId(provider.id);
    setConnectError("");
    setConnectState("idle");
    // The sheet is closing now. Start real API key verification immediately and
    // contract the main button into a circle once the sheet clears the view.
    void handleConnect(provider.id, key, { afterSheetClose: true });
  };

  const handleConnect = async (
    targetProviderId = providerId,
    targetApiKey = apiKey,
    options?: { afterSheetClose?: boolean },
  ) => {
    const key = targetApiKey.trim();
    if (!key || !targetProviderId || connectPendingRef.current || movingRef.current) return;
    if (!isTauri()) {
      setConnectError("连接验证需要在桌面应用中进行，请运行桌面客户端。");
      message.error("连接验证需要在桌面应用中进行，请运行桌面客户端。");
      return;
    }
    connectPendingRef.current = true;
    setIsConnecting(true);
    setConnectError("");
    const transition = { duration: reducedMotion ? 0 : 0.2, ease: ONBOARDING_EASE };
    try {
      // Always verify the API key against the backend before showing √ or advancing.
      const validation = connectHarnessProvider(targetProviderId, key).then(
        () => ({ ok: true as const }),
        (error: unknown) => ({ ok: false as const, error }),
      );
      if (options?.afterSheetClose) {
        await waitConnectMotion(220);
        if (!mountedRef.current) return;
      }
      setConnectState("connecting");
      const [result] = await Promise.all([validation, connectAnimation.start("collapsed", transition)]);
      if (!mountedRef.current) return;
      if (result.ok) {
        setConnectState("success");
        await waitConnectMotion(420);
        if (!mountedRef.current) return;
        goToStep(1);
      } else {
        setConnectState("error");
        await connectAnimation.start("expanded", transition);
        if (!mountedRef.current) return;
        console.error("provider connection failed:", result.error);
        setConnectError("连接失败，请检查 API Key 或网络后重试。");
        message.error("连接失败，请检查 API Key 或网络后重试。");
        inputRef.current?.focus();
      }
    } catch (error) {
      if (!mountedRef.current) return;
      console.error("onboarding connection failed:", error);
      setConnectState("error");
      await connectAnimation.start("expanded", transition);
      if (!mountedRef.current) return;
      setConnectError("连接过程失败，请重试。");
      message.error("连接过程失败，请重试。");
    } finally {
      connectPendingRef.current = false;
      if (mountedRef.current) {
        setIsConnecting(false);
      }
    }
  };

  const handleFinish = async () => {
    if (finishPendingRef.current || movingRef.current) return;
    finishPendingRef.current = true;
    setIsFinishing(true);
    setFinishError("");
    try {
      await setSandboxMode(sandboxMode);
      if (!finishPendingRef.current) return;
      // Keep existing settings keys and the backend permission boundary.
      localStorage.setItem("appLanguage", language);
      localStorage.setItem("workMode", workMode);
      localStorage.setItem("onboarding_complete", "true");
    } catch (error) {
      if (!finishPendingRef.current) return;
      console.error("onboarding settings save failed:", error);
      setFinishError("初始化设置保存失败，请重试。");
      message.error("初始化设置保存失败，请重试。");
      finishPendingRef.current = false;
      setIsFinishing(false);
      return;
    }
    try {
      const overlay = overlayRef.current, card = cardRef.current, welcome = welcomeRef.current;
      const point = pointRef.current, leftDoor = leftDoorRef.current, rightDoor = rightDoorRef.current;
      const leftSeam = leftSeamRef.current, rightSeam = rightSeamRef.current;
      if (!overlay || !card || !welcome || !point || !leftDoor || !rightDoor || !leftSeam || !rightSeam) {
        throw new Error("onboarding entrance elements are unavailable");
      }
      entranceRef.current = startOnboardingEntrance({
        overlay, card, welcome, point, doors: [leftDoor, rightDoor], seams: [leftSeam, rightSeam],
      }, window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      const completed = await entranceRef.current.finished;
      if (completed && finishPendingRef.current) onComplete();
    } catch (error) {
      if (!finishPendingRef.current) return;
      entranceRef.current?.cancel();
      entranceRef.current = null;
      console.error("onboarding entrance failed:", error);
      setFinishError("进入系统失败，请重试。");
      message.error("进入系统失败，请重试。");
      finishPendingRef.current = false;
      setIsFinishing(false);
    }
  };

  const current = STEPS[step];
  const transitionColor = activeIsDark ? "rgba(255,255,255,.72)" : "rgba(0,0,0,.58)";
  const transitionShadow = activeIsDark ? "0 0 12px rgba(255,255,255,.32)" : "0 0 12px rgba(0,0,0,.18)";
  const doorSurface = activeIsDark ? "rgba(255,255,255,.06)" : "rgba(0,0,0,.045)";

  return (
    <div ref={overlayRef} className="onboarding-overlay onboarding-arc absolute top-8 inset-x-0 bottom-0 z-50 flex items-center justify-center overflow-hidden" role="dialog" aria-modal="true" aria-label="初始化向导">
      <div className="absolute inset-0 z-10 pointer-events-none" aria-hidden="true">
        <div ref={leftDoorRef} className="onboarding-door absolute inset-y-0 left-0 w-1/2 bg-bg-base">
          <div className="absolute inset-0" style={{ backgroundColor: doorSurface }} />
          <div ref={leftSeamRef} className="onboarding-door-line absolute right-0 inset-y-0 w-px" style={{ backgroundColor: transitionColor, boxShadow: transitionShadow }} />
        </div>
        <div ref={rightDoorRef} className="onboarding-door absolute inset-y-0 right-0 w-1/2 bg-bg-base">
          <div className="absolute inset-0" style={{ backgroundColor: doorSurface }} />
          <div ref={rightSeamRef} className="onboarding-door-line absolute left-0 inset-y-0 w-px" style={{ backgroundColor: transitionColor, boxShadow: transitionShadow }} />
        </div>
      </div>
      <div ref={pointRef} aria-hidden="true" className="onboarding-transition-dot absolute left-1/2 top-1/2 z-20 h-px w-px rounded-full" style={{ backgroundColor: transitionColor, boxShadow: transitionShadow }} />
      <div ref={welcomeRef} aria-hidden="true" className="onboarding-welcome-text absolute z-50 text-3xl font-bold tracking-wider text-text-base pointer-events-none">
        {t("settings.personalize.greetingPrefix")}{welcomeName || t("settings.personalize.greetingDefaultName")}
      </div>
      <div ref={cardRef} className="onboarding-card onboarding-shell relative z-30 text-text-base" aria-busy={isFinishing || moving}>
        <aside className="onboarding-story">
          <OnboardingBanner />
          <div className="onboarding-story-chrome">
            <div className="onboarding-wordmark"><img src="/logo.png" alt="" /><span>DeepAgent <span>Studio</span></span></div>
          </div>
        </aside>
        <main className="onboarding-content"><div className="onboarding-form-wrap">
        <div className="onboarding-step-count">0{step + 1} / 0{STEPS.length}</div>
        <div className="relative" style={{ overflow: moving ? "hidden" : "visible" }}>
          <AnimatePresence initial={false} mode="popLayout" custom={direction}>
            <OnboardingPanel key={step} direction={direction} disabled={moving || isFinishing} onEntered={() => { movingRef.current = false; setMoving(false); }}>
              <header className="onboarding-panel-header text-center">
                {step > 0 && <div className="onboarding-emblem"><current.icon aria-hidden="true" /></div>}
                <h1 tabIndex={-1} className={`mb-2 outline-none ${step === 0 ? "onboarding-api-heading" : "text-2xl"}`}>
                  {step === 0 ? <>通过 <OnboardingProviderSheet providers={providers} selectedId={providerId} apiKey={apiKey} disabled={isConnecting} onApplied={(provider, key) => { void applyProvider(provider, key); }} /> API 进行使用</> : current.title}
                </h1>
                {current.description && <p className="text-sm text-text-secondary">{current.description}</p>}
              </header>
              {step === 0 && (
                <div>
                  <div className="onboarding-provider-key">
                    <Input ref={inputRef} label="API Key" id="onboarding-api-key" type={keyVisible ? "text" : "password"} value={apiKey} readOnly={isConnecting} autoComplete="new-password" spellCheck={false} placeholder="sk-..." aria-invalid={!!connectError}
                      onChange={event => { setApiKey(event.target.value); setConnectError(""); setConnectState("idle"); }}
                      onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); void handleConnect(); } }} />
                    <Button variant="ghost" animateLabel={false} disabled={isConnecting} aria-label={keyVisible ? "隐藏密钥" : "显示密钥"} aria-pressed={keyVisible} onClick={() => setKeyVisible(value => !value)}>
                      {keyVisible ? <EyeOff className="h-[15px] w-[15px]" /> : <Eye className="h-[15px] w-[15px]" />}
                    </Button>
                  </div>
                  <p className="onboarding-key-note"><Lock size={12} aria-hidden="true" />密钥由本机凭据存储保护</p>
                </div>
              )}
              {step === 1 && <OnboardingChoices label="系统主题" value={mode} layout="theme" onChange={selectTheme} options={[
                { id: "light", title: "浅色", icon: Sun },
                { id: "dark", title: "深色", icon: Moon },
                { id: "system", title: "系统", icon: Monitor },
              ]} />}
              {step === 2 && (
                <DropdownMenu ariaLabel="系统语言" className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu"
                  label={SUPPORTED_LANGUAGES.find(item => item.id === language)?.label ?? "选择语言"}
                  items={SUPPORTED_LANGUAGES.map(item => ({ label: item.label, icon: <Check size={14} style={{ visibility: language === item.id ? "visible" : "hidden" }} aria-hidden="true" />, onSelect: () => {
                      void i18n.changeLanguage(item.id).then(() => { if (mountedRef.current) setLanguage(item.id); }).catch(error => { console.error("onboarding language change failed:", error); message.error("语言切换失败，请重试"); });
                  } }))} />
              )}
              {step === 3 && (
                <OnboardingSandboxInstall
                  status={sandboxStatus}
                  onStatusChange={setSandboxStatus}
                  onBack={() => goToStep(2)}
                  onNext={() => goToStep(4)}
                  onSkip={() => goToStep(4)}
                />
              )}
              {step === 4 && <OnboardingChoices<SandboxMode> label="沙箱权限" value={sandboxMode} onChange={setSandboxModeState} layout="sandbox" options={[
                { id: "read_only", title: "只读模式", description: "只能阅读当前项目文件，不能修改文件。", icon: Eye },
                { id: "workspace_write", title: "项目内读写", description: "允许读取和修改当前项目，推荐日常开发使用。", icon: FolderOpen, recommended: true },
                { id: "full_access", title: "完全访问", description: "允许读写项目外文件，适合跨目录操作时使用。", icon: LockOpen },
              ]} />}
              {step === 5 && <OnboardingChoices<"code" | "daily"> label="工作模式" value={workMode} onChange={setWorkMode} layout="work" options={[
                { id: "code", title: "适用于编程", description: "更具技术性的回复和控制", icon: Terminal },
                { id: "daily", title: "适用于日常工作", description: "同样强大，技术细节更少", icon: MessagesSquare },
              ]} />}
              {step !== 3 && (
                <footer className={`onboarding-actions ${step === 0 ? "onboarding-actions-connect" : ""}`}>
                  {step > 0 && <Button variant="secondary" className="onboarding-back" onClick={() => goToStep(step - 1)}>上一步</Button>}
                  {step === 0 ? (
                    <motion.div initial="expanded" animate={connectAnimation} variants={{ expanded: { width: "100%", borderRadius: `${continuousRadius(12)}px`, "--connect-corner-curvature": CORNER_CURVATURE }, collapsed: { width: "46px", borderRadius: "23px", "--connect-corner-curvature": 1 } }} className="onboarding-connect-control">
                    <Button animateLabel={false} onClick={() => { void handleConnect(); }} disabled={!providerId || !apiKey.trim() || isConnecting} aria-busy={isConnecting} aria-label={{ idle: "确定连接", connecting: "正在连接", success: "连接成功", error: "重试连接" }[connectState]} data-connect-state={connectState} className="onboarding-primary w-full min-w-0 overflow-hidden px-0 disabled:opacity-50 data-[connect-state=connecting]:disabled:opacity-100 data-[connect-state=success]:disabled:opacity-100">
                      <motion.span key={connectState} initial={reducedMotion ? false : { opacity: 0, scale: connectState === "success" ? 0.72 : 1 }} animate={{ opacity: 1, scale: 1 }} transition={{ duration: reducedMotion ? 0 : 0.18, ease: ONBOARDING_EASE }} className="inline-flex items-center justify-center gap-2 whitespace-nowrap" aria-hidden="true">
                        {connectState === "connecting" ? <LoaderCircle className="h-4 w-4 motion-safe:animate-spin" /> : connectState === "success" ? <Check className="h-[18px] w-[18px]" strokeWidth={2.25} /> : connectState === "error" ? "重试连接" : "确定连接"}
                      </motion.span>
                    </Button></motion.div>
                  ) : step === 5 ? (
                    <Button ref={finishButtonRef} onClick={handleFinish} disabled={isFinishing} className="onboarding-primary flex-1" aria-busy={isFinishing}>{isFinishing && <LoaderCircle className="h-4 w-4 motion-safe:animate-spin" aria-hidden="true" />}{isFinishing ? "保存中…" : "进入系统"}</Button>
                  ) : <Button className="onboarding-primary flex-1" onClick={() => goToStep(step + 1)}>下一步</Button>}
                </footer>
              )}
            </OnboardingPanel>
          </AnimatePresence>
        </div>
        </div></main>
      </div>
    </div>
  );
}
