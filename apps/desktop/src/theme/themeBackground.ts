import { formatHex, parseHex, relativeLuminance } from "./colorUtils";
import type { ThemeBackgroundImage, ThemePalette, ThemePreferences, WallpaperContrastSample } from "./themeTypes";

export const BACKGROUND_IMAGE_ACCEPT = "image/png,image/jpeg,image/webp";
export const MAX_BACKGROUND_FILE_BYTES = 10 * 1024 * 1024;
export const MAX_BACKGROUND_DATA_URL_LENGTH = 1024 * 1024;
export const DEFAULT_BACKGROUND_STRENGTH = 15;
export const MAX_BACKGROUND_STRENGTH = 100;
const SAMPLE_EDGE = 64;
const READING_OPACITY_LIMIT = 0.15;
const CHROME_OPACITY_LIMIT = 0.40;
const MIN_CONTRAST = 4.5;
const CHANNELS = ["r", "g", "b"] as const;
const ANY_IMAGE: WallpaperContrastSample = {
  minLuminance: 0, maxLuminance: 1,
  minRgb: { r: 0, g: 0, b: 0 }, maxRgb: { r: 255, g: 255, b: 255 },
};

type ImageErrorCode = "unsupported" | "tooLarge" | "decode" | "encode";

export class BackgroundImageError extends Error {
  constructor(readonly code: ImageErrorCode) {
    super(`Background image: ${code}`);
    this.name = "BackgroundImageError";
  }
}

export function normalizeBackgroundStrength(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.round(Math.max(0, Math.min(MAX_BACKGROUND_STRENGTH, value)))
    : DEFAULT_BACKGROUND_STRENGTH;
}

function normalizeContrastSample(value: unknown): WallpaperContrastSample | undefined {
  if (!value || typeof value !== "object") return;
  const { minLuminance, maxLuminance, minRgb, maxRgb } = value as Partial<WallpaperContrastSample>;
  const channel = (n: unknown): n is number => typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 255;
  if (!minRgb || !maxRgb || !CHANNELS.every(key => channel(minRgb[key]) && channel(maxRgb[key]) && minRgb[key] <= maxRgb[key])) return;
  if (typeof minLuminance !== "number" || typeof maxLuminance !== "number" ||
    !(0 <= minLuminance && minLuminance <= maxLuminance && maxLuminance <= 1)) return;
  return { minLuminance, maxLuminance, minRgb, maxRgb };
}

function sampleWallpaper(canvas: HTMLCanvasElement): WallpaperContrastSample | undefined {
  const sample = document.createElement("canvas");
  sample.width = sample.height = SAMPLE_EDGE;
  const context = sample.getContext("2d", { willReadFrequently: true });
  if (!context) throw new BackgroundImageError("encode");
  context.drawImage(canvas, 0, 0, SAMPLE_EDGE, SAMPLE_EDGE);
  const { data } = context.getImageData(0, 0, SAMPLE_EDGE, SAMPLE_EDGE);
  let minLuminance = 1, maxLuminance = 0;
  const minRgb = { r: 255, g: 255, b: 255 }, maxRgb = { r: 0, g: 0, b: 0 };
  for (let i = 0; i < data.length; i += 4) {
    // Transparent pixels reveal the theme itself; bound partial alpha as opaque.
    if (data[i + 3] === 0) continue;
    const rgb = { r: data[i], g: data[i + 1], b: data[i + 2] };
    const luminance = relativeLuminance(rgb);
    minLuminance = Math.min(minLuminance, luminance);
    maxLuminance = Math.max(maxLuminance, luminance);
    for (const key of CHANNELS) {
      minRgb[key] = Math.min(minRgb[key], rgb[key]);
      maxRgb[key] = Math.max(maxRgb[key], rgb[key]);
    }
  }
  return minLuminance <= maxLuminance ? { minLuminance, maxLuminance, minRgb, maxRgb } : undefined;
}

/** Check both luminance endpoints and conservative sRGB channel bounds.
 * Legacy images without a sample use the full black-to-white range. */
export function wallpaperOpacityLimit(image: ThemeBackgroundImage | null, palette: Pick<ThemePalette, "background" | "foreground">): number {
  if (!image) return CHROME_OPACITY_LIMIT;
  const base = parseHex(palette.background), ink = parseHex(palette.foreground);
  if (!base || !ink) return 0;
  const background = relativeLuminance(base), foreground = relativeLuminance(ink);
  const lighterText = foreground > background;
  const threshold = lighterText ? (foreground + 0.05) / MIN_CONTRAST - 0.05 : (foreground + 0.05) * MIN_CONTRAST - 0.05;
  const safe = (luminance: number) => lighterText ? luminance <= threshold : luminance >= threshold;
  if (!safe(background)) return 0;
  const sample = image.contrastSample ?? ANY_IMAGE;
  const adverseLuminance = lighterText ? sample.maxLuminance : sample.minLuminance;
  const adverseColor = lighterText ? sample.maxRgb : sample.minRgb;
  for (let percent = CHROME_OPACITY_LIMIT * 100; percent > 0; percent--) {
    const strength = percent / 100;
    const mixed = {
      r: base.r + (adverseColor.r - base.r) * strength,
      g: base.g + (adverseColor.g - base.g) * strength,
      b: base.b + (adverseColor.b - base.b) * strength,
    };
    if (safe(background + (adverseLuminance - background) * strength) && safe(relativeLuminance(mixed))) return strength;
  }
  return 0;
}

export function normalizeBackgroundImage(value: unknown): ThemeBackgroundImage | null {
  if (!value || typeof value !== "object") return null;
  const image = value as Record<string, unknown>;
  if (
    typeof image.dataUrl !== "string" ||
    image.dataUrl.length > MAX_BACKGROUND_DATA_URL_LENGTH ||
    !/^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(image.dataUrl)
  ) return null;
  const contrastSample = normalizeContrastSample(image.contrastSample);
  return {
    dataUrl: image.dataUrl,
    ...(contrastSample ? { contrastSample } : {}),
    name: typeof image.name === "string"
      ? image.name.replace(/[\u0000-\u001f\u007f]/g, "").slice(0, 255)
      : "",
  };
}

/** The shared percentage covers the full safe range in every theme. */
export function wallpaperOpacity(value: number, limit: number): number {
  const strength = normalizeBackgroundStrength(value);
  // Leave room above the default even when a high-contrast image has a low limit.
  const atDefault = Math.min(READING_OPACITY_LIMIT, limit * 0.75);
  if (strength <= DEFAULT_BACKGROUND_STRENGTH) return atDefault * (strength / DEFAULT_BACKGROUND_STRENGTH);
  const progress = (strength - DEFAULT_BACKGROUND_STRENGTH) / (MAX_BACKGROUND_STRENGTH - DEFAULT_BACKGROUND_STRENGTH);
  return atDefault + progress * (limit - atDefault);
}

export function previewWallpaperOpacity(opacity: number): void {
  const root = document.documentElement;
  if (!root.classList.contains("theme-custom-background")) return;
  root.style.setProperty("--app-wallpaper-opacity", String(opacity));
  root.style.setProperty("--app-wallpaper-reading-shade", String(opacity > READING_OPACITY_LIMIT ? 1 - READING_OPACITY_LIMIT / opacity : 0));
}

/** Shared by startup and the provider; never loads remote or arbitrary CSS URLs. */
export function applyThemeBackground(preferences: ThemePreferences, palette: ThemePalette): boolean {
  const root = document.documentElement;
  const canvasWindow = new URLSearchParams(window.location.hash.slice(1)).get("window") === "canvas";
  const image = canvasWindow ? null : normalizeBackgroundImage(preferences.backgroundImage);
  root.classList.toggle("theme-custom-background", image !== null);
  if (image) {
    const base = parseHex(palette.background), elevated = parseHex(palette.elevated);
    root.style.setProperty("--app-background-image", `url("${image.dataUrl}")`);
    root.style.setProperty("--app-wallpaper-base", base ? formatHex(base) : "#fff");
    root.style.setProperty("--app-wallpaper-elevated", elevated ? formatHex(elevated) : "var(--app-wallpaper-base)");
    previewWallpaperOpacity(wallpaperOpacity(preferences.backgroundStrength, wallpaperOpacityLimit(image, palette)));
  } else {
    for (const key of ["--app-background-image", "--app-wallpaper-base", "--app-wallpaper-elevated", "--app-wallpaper-opacity", "--app-wallpaper-reading-shade"]) root.style.removeProperty(key);
  }
  const translucentWindow = preferences.translucentSidebar && !image && !canvasWindow;
  root.classList.toggle("theme-translucent-sidebar", translucentWindow);
  return translucentWindow;
}

/** Decode and re-encode locally, bounding both display dimensions and storage size. */
export async function prepareBackgroundImage(file: File): Promise<ThemeBackgroundImage> {
  if (!BACKGROUND_IMAGE_ACCEPT.split(",").includes(file.type)) {
    throw new BackgroundImageError("unsupported");
  }
  if (file.size === 0 || file.size > MAX_BACKGROUND_FILE_BYTES) {
    throw new BackgroundImageError("tooLarge");
  }
  const url = URL.createObjectURL(file);
  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve();
      image.onerror = () => reject(new BackgroundImageError("decode"));
      image.src = url;
    });
    if (!image.naturalWidth || !image.naturalHeight ||
      image.naturalWidth * image.naturalHeight > 40_000_000) {
      throw new BackgroundImageError("decode");
    }
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d");
    if (!context) throw new BackgroundImageError("encode");
    for (const maxEdge of [2560, 1920, 1280]) {
      const scale = Math.min(1, maxEdge / Math.max(image.naturalWidth, image.naturalHeight));
      canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
      canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const result = normalizeBackgroundImage({
        dataUrl: canvas.toDataURL("image/webp", 0.82), name: file.name,
      });
      if (result) {
        const contrastSample = sampleWallpaper(canvas);
        return contrastSample ? { ...result, contrastSample } : result;
      }
    }
    throw new BackgroundImageError("encode");
  } finally {
    URL.revokeObjectURL(url);
  }
}
