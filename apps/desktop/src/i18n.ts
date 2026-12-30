import i18n from "i18next";
import type { Resource } from "i18next";
import { initReactI18next } from "react-i18next";
import { invoke, isTauri } from "@tauri-apps/api/core";

import en from "./locales/en.json";
import zh from "./locales/zh.json";
import {
  APP_LANGUAGE_KEY,
  APP_LANGUAGE_MODE_KEY,
  FALLBACK_LANGUAGE,
  languageFromCountryCode,
  languageFromLocale,
  normalizeLanguage,
  type SupportedLanguage,
} from "./locale";

const localeLoaders = {
  en: () => import("./locales/en.json"),
  sq: () => import("./locales/sq.json"),
  is: () => import("./locales/is.json"),
  ka: () => import("./locales/ka.json"),
  mk: () => import("./locales/mk.json"),
  mn: () => import("./locales/mn.json"),
  my: () => import("./locales/my.json"),
  ja: () => import("./locales/ja.json"),
  so: () => import("./locales/so.json"),
  hy: () => import("./locales/hy.json"),
  "zh-TW": () => import("./locales/zh-TW.json"),
  "zh-HK": () => import("./locales/zh-HK.json"),
} as const;

async function loadLanguage(language: SupportedLanguage) {
  if (language === FALLBACK_LANGUAGE) return;
  if (i18n.hasResourceBundle(language, "translation")) return;
  const module = await localeLoaders[language]();
  i18n.addResourceBundle(language, "translation", module.default, true, true);
}

const resources: Resource = {
  [FALLBACK_LANGUAGE]: { translation: zh },
  en: { translation: en },
};

i18n.use(initReactI18next).init({
  resources,
  lng: FALLBACK_LANGUAGE,
  // Chinese variants fall back to Simplified Chinese. Other locales fall back
  // to English so an incomplete translation never silently mixes in Chinese.
  fallbackLng: (language?: string) => language?.startsWith("zh-") ? [FALLBACK_LANGUAGE, "en"]
    : language === FALLBACK_LANGUAGE ? ["en"] : ["en"],
  interpolation: {
    escapeValue: false,
  },
});

const originalChangeLanguage = i18n.changeLanguage.bind(i18n);
let languageRequest = 0;
i18n.changeLanguage = async (lng?: string, callback?: Parameters<typeof i18n.changeLanguage>[1]) => {
  const request = ++languageRequest;
  const normalized = normalizeLanguage(lng);
  await loadLanguage(normalized);
  if (request !== languageRequest) {
    callback?.(null, i18n.t);
    return i18n.t;
  }
  return originalChangeLanguage(normalized, callback);
};

function readStoredLanguage(): { language: SupportedLanguage | null; manual: boolean } {
  const raw = localStorage.getItem(APP_LANGUAGE_KEY);
  if (!raw) return { language: null, manual: false };
  const language = normalizeLanguage(raw);
  return { language, manual: localStorage.getItem(APP_LANGUAGE_MODE_KEY) !== "auto" };
}

async function detectIpLanguage(): Promise<SupportedLanguage | null> {
  if (!isTauri()) return null;
  try {
    const countryCode = await invoke<string | null>("detect_ip_locale");
    return languageFromCountryCode(countryCode);
  } catch {
    return null;
  }
}

/** Resolve language before React renders the first screen, without a database. */
export async function initializeAppLanguage(): Promise<SupportedLanguage> {
  const stored = readStoredLanguage();
  const browserLanguage = languageFromLocale(navigator.languages?.[0] ?? navigator.language);
  const detected = stored.manual ? stored.language : browserLanguage ?? await detectIpLanguage();
  const language = detected ?? FALLBACK_LANGUAGE;
  await i18n.changeLanguage(language);
  if (!stored.manual) {
    localStorage.setItem(APP_LANGUAGE_KEY, language);
    localStorage.setItem(APP_LANGUAGE_MODE_KEY, "auto");
  }
  return language;
}

export default i18n;
