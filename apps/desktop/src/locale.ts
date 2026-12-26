export const FALLBACK_LANGUAGE = "zh" as const;
export const APP_LANGUAGE_KEY = "appLanguage";
export const APP_LANGUAGE_MODE_KEY = "appLanguageMode";

export const SUPPORTED_LANGUAGES = [
  "zh", "en", "sq", "is", "ka", "mk", "mn", "my", "ja", "so", "hy", "zh-TW", "zh-HK",
] as const;

export type SupportedLanguage = (typeof SUPPORTED_LANGUAGES)[number];

export function normalizeLanguage(value: string | null | undefined): SupportedLanguage {
  if (value && (SUPPORTED_LANGUAGES as readonly string[]).includes(value)) return value as SupportedLanguage;
  return FALLBACK_LANGUAGE;
}

/** Resolve a browser/OS locale without making a network request. */
export function languageFromLocale(value: string | null | undefined): SupportedLanguage | null {
  const locale = value?.trim().toLowerCase();
  if (!locale) return null;
  if (locale === "zh-tw" || locale.startsWith("zh-hant-tw")) return "zh-TW";
  if (locale === "zh-hk" || locale.startsWith("zh-hant-hk")) return "zh-HK";
  if (locale.startsWith("zh")) return "zh";
  if (locale.startsWith("ja")) return "ja";
  if (locale.startsWith("sq")) return "sq";
  if (locale.startsWith("is")) return "is";
  if (locale.startsWith("ka")) return "ka";
  if (locale.startsWith("mk")) return "mk";
  if (locale.startsWith("mn")) return "mn";
  if (locale.startsWith("my")) return "my";
  if (locale.startsWith("so")) return "so";
  if (locale.startsWith("hy")) return "hy";
  if (locale.startsWith("en")) return "en";
  return null;
}

/** Map the small set of countries with bundled translations. */
export function languageFromCountryCode(value: string | null | undefined): SupportedLanguage | null {
  const country = value?.trim().toUpperCase();
  switch (country) {
    case "CN": return "zh";
    case "TW": return "zh-TW";
    case "HK":
    case "MO": return "zh-HK";
    case "JP": return "ja";
    case "AL": return "sq";
    case "IS": return "is";
    case "GE": return "ka";
    case "MK": return "mk";
    case "MN": return "mn";
    case "MM": return "my";
    case "SO": return "so";
    case "AM": return "hy";
    case "US":
    case "GB":
    case "CA":
    case "AU":
    case "NZ": return "en";
    default: return null;
  }
}
