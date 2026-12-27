import { useEffect, useRef, useState } from "react";
import { ArrowRight, ArrowUpRight, Check, Eye, EyeOff, FolderOpen, LoaderCircle, Lock, LockOpen, MessagesSquare, Monitor, Moon, Sun, Terminal } from "lucide-react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { getWelcomeName, isTauri, openExternalUrl, setSandboxMode, setWelcomeName as persistWelcomeName, type SandboxMode } from "../api";
import type { SandboxieStatus } from "../types";
import { connectHarnessProvider, getHarnessModelSelection, listHarnessProviders, type HarnessProviderView } from "../harnessModelsApi";
import { message } from "./message";
import { useTranslation } from "react-i18next";
import { useThemeContext } from "../theme/ThemeProvider";
import { useThemeSweep } from "./liquid-glass/use-theme-sweep";
import { startOnboardingEntrance, type OnboardingEntrance } from "./onboardingEntrance";
import { ONBOARDING_EASE, OnboardingChoices, OnboardingPanel } from "./onboardingMotion";
import { OnboardingBanner } from "./OnboardingBanner";
import { OnboardingProviderSheet } from "./OnboardingProviderSheet";
import { OnboardingSandboxInstall, type SandboxInstallPhase } from "./OnboardingSandboxInstall";
import "./OnboardingWizard.css";
import { Button } from "./arc/button/button";
import { Button as LinkButton } from "./shadcn/button";
import { Input } from "./arc/input/input";
import { DropdownMenu } from "./arc/dropdown-menu/dropdown-menu";

const SUPPORTED_LANGUAGES = [
  { id: "zh", label: "中文 (简体)" },
  { id: "en", label: "English" },
  { id: "zh-TW", label: "中文 (繁體 - 台灣)" },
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
  const language = i18n.language;
  const requestedLanguage = useRef<string | null>(null);
  useEffect(() => {
    if (requestedLanguage.current !== language) return;
    requestedLanguage.current = null;
    try {
      localStorage.setItem("appLanguage", language);
      localStorage.setItem("appLanguageMode", "manual");
    }
    catch (error) { console.error("failed to remember onboarding language", error); }
  }, [language]);
  const [resourceInitSkipped, setResourceInitSkipped] = useState(false);
  const [resourcePhase, setResourcePhase] = useState<SandboxInstallPhase>("detecting");
  const resourceHint = resourcePhase === "detecting" ? t("onboarding.resourceDetectHint")
    : resourcePhase === "ready" ? t("onboarding.resourceReadyHint")
    : resourcePhase === "error" ? t("onboarding.resourceRetryHint") : t("onboarding.resourceInitHint");
  const STEPS = [
    { title: t("onboarding.api"), description: "" },
    { title: t("onboarding.theme"), description: t("onboarding.themeHint") },
    { title: t("onboarding.language"), description: t("onboarding.languageHint") },
    { title: t("onboarding.resourceInit"), description: resourceHint },
    { title: t("onboarding.permissions"), description: t("onboarding.permissionsHint") },
    { title: t("onboarding.mode"), description: t("onboarding.modeHint") },
  ] as const;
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
    };
  }, []);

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
    Promise.all([listHarnessProviders(), getHarnessModelSelection().catch(() => undefined)]).then(([result, selection]) => {
      if (!active) return;
      const enabled = result.filter(provider => provider.enabled);
      // Only a confirmed first setup may default to the first enabled connection.
      // If the saved route cannot be read, let the user choose where to send the key.
      const initial = selection === null ? enabled[0] : enabled.find(provider => provider.id === selection?.providerId);
      setProviders(enabled);
      setProviderId(initial?.id ?? "");
      if (!enabled.length) message.error(t("onboarding.noProviders"));
    }).catch(error => {
      if (!active) return;
      console.error("onboarding providers could not load:", error);
      message.error(t("onboarding.providersFailed"));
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
    const target = resourceInitSkipped && next === 3 ? 4 : next;
    if (movingRef.current || finishPendingRef.current || target < 0 || target >= STEPS.length) return;
    if (target === 0) setConnectState("idle");
    movingRef.current = true;
    setMoving(true);
    setDirection(target > step ? 1 : -1);
    setStep(target);
  };

  const skipResourceInit = () => {
    if (finishPendingRef.current) return;
    setResourceInitSkipped(true);
    movingRef.current = false;
    setMoving(false);
    setDirection(1);
    setStep(4);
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
      setConnectError(t("onboarding.desktopOnly"));
      message.error(t("onboarding.desktopOnly"));
      return;
    }
    connectPendingRef.current = true;
    setIsConnecting(true);
    setConnectError("");
    try {
      // Always verify the API key against the backend before showing √ or advancing.
      const validation = connectHarnessProvider(targetProviderId, key).then(
        () => ({ ok: true as const }),
        (error: unknown) => ({ ok: false as const, error }),
      );
      if (options?.afterSheetClose) {
        await waitConnectMotion(100);
        if (!mountedRef.current) return;
      }
      setConnectState("connecting");
      const result = await validation;
      if (!mountedRef.current) return;
      if (result.ok) {
        setConnectState("success");
        await waitConnectMotion(420);
        if (!mountedRef.current) return;
        goToStep(1);
      } else {
        setConnectState("error");
        console.error("provider connection failed:", result.error);
        setConnectError(t("onboarding.connectionFailed"));
        message.error(t("onboarding.connectionFailed"));
        inputRef.current?.focus();
      }
    } catch (error) {
      if (!mountedRef.current) return;
      console.error("onboarding connection failed:", error);
      setConnectState("error");
      setConnectError(t("onboarding.connectError"));
      message.error(t("onboarding.connectError"));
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
      setFinishError(t("onboarding.saveFailed"));
      message.error(t("onboarding.saveFailed"));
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
      setFinishError(t("onboarding.openFailed"));
      message.error(t("onboarding.openFailed"));
      finishPendingRef.current = false;
      setIsFinishing(false);
    }
  };

  const current = STEPS[step];
  const total = STEPS.length - Number(resourceInitSkipped);
  const position = resourceInitSkipped && step > 3 ? step : step + 1;
  const stepLabel = t("onboarding.stepLabel", { step: position, total });
  const provider = providers.find(item => item.id === providerId);
  const keyPage = provider?.id === "deepseek" && provider.websiteUrl === "https://www.deepseek.com/"
    ? "https://platform.deepseek.com/api_keys"
    : provider?.websiteUrl;
  const transitionColor = activeIsDark ? "rgba(255,255,255,.72)" : "rgba(0,0,0,.58)";
  const transitionShadow = activeIsDark ? "0 0 12px rgba(255,255,255,.32)" : "0 0 12px rgba(0,0,0,.18)";
  const doorSurface = activeIsDark ? "rgba(255,255,255,.06)" : "rgba(0,0,0,.045)";

  return (
    <div ref={overlayRef} className="onboarding-overlay onboarding-arc absolute inset-x-0 bottom-0 z-50 flex items-center justify-center overflow-hidden" role="dialog" aria-modal="true" aria-label={t("onboarding.wizard")}>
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
        <main className="onboarding-content"><div className="onboarding-form-wrap">
        <div className="onboarding-brand-row">
          <div className="onboarding-wordmark"><img src="/logo.png" alt="" /><span>DeepAgent Studio</span></div>
        </div>
        <div className="relative" style={{ overflow: moving ? "hidden" : "visible" }}>
          <AnimatePresence initial={false} mode="popLayout" custom={direction}>
            <OnboardingPanel key={step} direction={direction} disabled={moving || isFinishing} onEntered={() => { movingRef.current = false; setMoving(false); }}>
              <header className="onboarding-panel-header">
                <div className="onboarding-title-row">
                  <h1 tabIndex={-1} className={`outline-none ${step === 0 ? "onboarding-api-heading" : "text-2xl"}`}>
                    {current.title}
                  </h1>
                  <div className="onboarding-steps" role="progressbar" aria-label={t("onboarding.wizard")}
                    aria-valuemin={0} aria-valuemax={total} aria-valuenow={position} aria-valuetext={stepLabel}>
                    {STEPS.slice(0, total).map((_, index) => <span key={index} data-filled={index < position} />)}
                  </div>
                </div>
                {current.description && <p className="mt-2 text-sm text-text-secondary">{current.description}</p>}
              </header>
              {step === 0 && (
                <div className="onboarding-connection">
                  <div className="onboarding-menu-field">
                    <span>{t("onboarding.provider")}</span>
                    <OnboardingProviderSheet providers={providers} selectedId={providerId} apiKey={apiKey} disabled={isConnecting} onApplied={applyProvider} />
                  </div>
                  <div className="onboarding-provider-key">
                    <Input ref={inputRef} label="API Key" id="onboarding-api-key" type={keyVisible ? "text" : "password"} value={apiKey} readOnly={isConnecting} autoComplete="new-password" spellCheck={false} placeholder="sk-..." error={connectError} aria-describedby={connectError ? undefined : "onboarding-key-note"}
                      onChange={event => { setApiKey(event.target.value); setConnectError(""); setConnectState("idle"); }}
                      onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); void handleConnect(); } }} />
                    <Button variant="ghost" className="ui-icon-button" animateLabel={false} disabled={isConnecting} aria-label={keyVisible ? t("onboarding.hideKey") : t("onboarding.showKey")} aria-pressed={keyVisible} onClick={() => setKeyVisible(value => !value)}>
                      {keyVisible ? <EyeOff size={16} strokeWidth={1.8} /> : <Eye size={16} strokeWidth={1.8} />}
                    </Button>
                    {keyPage && /^https?:\/\//i.test(keyPage) && (
                      <LinkButton variant="ghost" size="sm" className="onboarding-get-key"
                        onClick={() => void openExternalUrl(keyPage).catch(() => message.error(t("onboarding.keyPageFailed")))}>
                        {t("onboarding.getKey")}<ArrowUpRight size={16} aria-hidden="true" />
                      </LinkButton>
                    )}
                  </div>
                </div>
              )}
              {step === 1 && <OnboardingChoices label={t("onboarding.themeLabel")} value={mode} layout="theme" onChange={selectTheme} options={[
                { id: "light", title: t("onboarding.light"), icon: Sun },
                { id: "dark", title: t("onboarding.dark"), icon: Moon },
                { id: "system", title: t("onboarding.system"), icon: Monitor },
              ]} />}
              {step === 2 && (
                <DropdownMenu ariaLabel={t("onboarding.languageLabel")} className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu"
                  label={SUPPORTED_LANGUAGES.find(item => item.id === language)?.label ?? t("onboarding.language")}
                  items={SUPPORTED_LANGUAGES.map(item => ({ label: item.label, icon: <Check size={16} style={{ visibility: language === item.id ? "visible" : "hidden" }} aria-hidden="true" />, onSelect: () => {
                      requestedLanguage.current = item.id;
                      void i18n.changeLanguage(item.id).catch(error => { console.error("onboarding language change failed:", error); message.error(t("onboarding.languageFailed")); });
                  } }))} />
              )}
              {step === 3 && (
                <OnboardingSandboxInstall
                  status={sandboxStatus}
                  onStatusChange={setSandboxStatus}
                  onPhaseChange={setResourcePhase}
                  onNoResources={skipResourceInit}
                  onBack={() => goToStep(2)}
                  onNext={() => goToStep(4)}
                  onSkip={() => goToStep(4)}
                />
              )}
              {step === 4 && <OnboardingChoices<SandboxMode> label={t("onboarding.permissions")} value={sandboxMode} onChange={setSandboxModeState} layout="sandbox" options={[
                { id: "read_only", title: t("onboarding.readOnly"), description: t("onboarding.readOnlyHint"), icon: Eye },
                { id: "workspace_write", title: t("onboarding.workspace"), description: t("onboarding.workspaceHint"), icon: FolderOpen, recommended: true },
                { id: "full_access", title: t("onboarding.full"), description: t("onboarding.fullHint"), icon: LockOpen },
              ]} />}
              {step === 5 && <OnboardingChoices<"code" | "daily"> label={t("onboarding.mode")} value={workMode} onChange={setWorkMode} layout="work" options={[
                { id: "code", title: t("onboarding.code"), description: t("onboarding.codeHint"), icon: Terminal },
                { id: "daily", title: t("onboarding.daily"), description: t("onboarding.dailyHint"), icon: MessagesSquare },
              ]} />}
              {step !== 3 && (
                <footer className={`onboarding-actions ${step === 0 ? "onboarding-actions-connect" : ""}`}>
                  {step > 0 && <Button animateLabel={false} variant="secondary" className="onboarding-back" onClick={() => goToStep(resourceInitSkipped && step === 4 ? 2 : step - 1)}>{t("onboarding.back")}</Button>}
                  {step === 0 ? (
                    <div className="onboarding-connect-control">
                      <Button animateLabel={false} onClick={() => { void handleConnect(); }} disabled={!providerId || !apiKey.trim() || isConnecting} aria-busy={isConnecting} aria-label={{ idle: t("onboarding.connect"), connecting: t("onboarding.connecting"), success: t("onboarding.connected"), error: t("onboarding.retry") }[connectState]} data-connect-state={connectState} className="onboarding-primary w-full min-w-0 overflow-hidden px-0 disabled:opacity-50 data-[connect-state=connecting]:disabled:opacity-100 data-[connect-state=success]:disabled:opacity-100">
                        <motion.span key={connectState} initial={reducedMotion ? false : { opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: reducedMotion ? 0 : 0.1, ease: ONBOARDING_EASE }} className="inline-flex items-center justify-center gap-2 whitespace-nowrap" aria-hidden="true">
                          {connectState === "connecting" ? <LoaderCircle className="h-4 w-4 motion-safe:animate-spin" /> : connectState === "success" ? <Check size={16} strokeWidth={1.8} /> : connectState === "error" ? t("onboarding.retry") : <>{t("onboarding.connect")}<ArrowRight size={16} /></>}
                        </motion.span>
                      </Button>
                    </div>
                  ) : step === 5 ? (
                    <Button ref={finishButtonRef} onClick={handleFinish} disabled={isFinishing} className="onboarding-primary flex-1" aria-busy={isFinishing}>{isFinishing && <LoaderCircle className="h-4 w-4 motion-safe:animate-spin" aria-hidden="true" />}{isFinishing ? t("onboarding.saving") : t("onboarding.finish")}</Button>
                  ) : <Button animateLabel={false} className="onboarding-primary flex-1" onClick={() => goToStep(step + 1)}>{t("onboarding.next")}</Button>}
                </footer>
              )}
              {step === 0 && !connectError && (
                <div id="onboarding-key-note"><Lock size={16} aria-hidden="true" />{t("onboarding.protected")}</div>
              )}
            </OnboardingPanel>
          </AnimatePresence>
        </div>
        </div></main>
        <aside className="onboarding-story" aria-label={t("onboarding.features")}>
          <OnboardingBanner />
        </aside>
      </div>
    </div>
  );
}
