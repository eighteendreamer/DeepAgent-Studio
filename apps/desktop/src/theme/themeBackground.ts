import { formatHex, mixHex, parseHex, relativeLuminance } from "./colorUtils";
import type { ThemeBackgroundImage, ThemePalette, ThemePreferences, WallpaperContrastSample } from "./themeTypes";

export const BACKGROUND_IMAGE_ACCEPT = "image/png,image/jpeg,image/webp";
export const MAX_BACKGROUND_FILE_BYTES = 10 * 1024 * 1024;
export const MAX_BACKGROUND_DATA_URL_LENGTH = 1024 * 1024;
export const DEFAULT_BACKGROUND_STRENGTH = 15;
export const MAX_BACKGROUND_STRENGTH = 100;
const SAMPLE_EDGE = 64;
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

type WallpaperPalette = Pick<ThemePalette, "background" | "foreground"> & Partial<Pick<ThemePalette, "foregroundMuted">>;

function wallpaperSecondaryInk(palette: WallpaperPalette): string {
  return mixHex(palette.foreground, palette.foregroundMuted ?? palette.foreground, 0.3);
}

/** Limit the wallpaper seen through a text surface, not the wallpaper itself.
 * Per-channel bounds conservatively cover the sampled sRGB composites. */
export function wallpaperTextExposure(image: ThemeBackgroundImage | null, palette: WallpaperPalette, brightness = 1): number {
  const base = parseHex(palette.background), ink = parseHex(wallpaperSecondaryInk(palette));
  if (!base || !ink) return 0;
  const background = relativeLuminance(base), foreground = relativeLuminance(ink);
  const lighterText = foreground > background;
  const threshold = lighterText ? (foreground + 0.05) / MIN_CONTRAST - 0.05 : (foreground + 0.05) * MIN_CONTRAST - 0.05;
  const safe = (luminance: number) => lighterText ? luminance <= threshold : luminance >= threshold;
  if (!safe(background)) return 0;
  const sample = image?.contrastSample ?? ANY_IMAGE;
  // CSS brightness scales sRGB channels before opacity composites with the theme.
  const sampledColor = lighterText ? sample.maxRgb : sample.minRgb;
  const adverseColor = {
    r: sampledColor.r * brightness,
    g: sampledColor.g * brightness,
    b: sampledColor.b * brightness,
  };
  for (let percent = 100; percent > 0; percent--) {
    const opacity = percent / 100;
    const mixed = {
      r: base.r + (adverseColor.r - base.r) * opacity,
      g: base.g + (adverseColor.g - base.g) * opacity,
      b: base.b + (adverseColor.b - base.b) * opacity,
    };
    if (safe(relativeLuminance(mixed))) return opacity;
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

export function wallpaperOpacity(strength: number): number {
  return normalizeBackgroundStrength(strength) / MAX_BACKGROUND_STRENGTH;
}

export function wallpaperTextShade(opacity: number, exposure: number): number {
  return opacity > exposure ? 1 - exposure / opacity : 0;
}

export function previewWallpaperOpacity(opacity: number, exposure: number): void {
  const root = document.documentElement;
  if (!root.style.getPropertyValue("--app-background-image")) return;
  root.classList.toggle("theme-custom-background", opacity > 0);
  root.style.setProperty("--app-wallpaper-opacity", String(opacity));
  root.style.setProperty("--app-wallpaper-text-shade", String(wallpaperTextShade(opacity, exposure)));
}

/** Shared by startup and the provider; never loads remote or arbitrary CSS URLs. */
export function applyThemeBackground(preferences: ThemePreferences, palette: ThemePalette): boolean {
  const root = document.documentElement;
  const canvasWindow = new URLSearchParams(window.location.hash.slice(1)).get("window") === "canvas";
  const image = canvasWindow ? null : normalizeBackgroundImage(preferences.backgroundImage);
  const opacity = wallpaperOpacity(preferences.backgroundStrength);
  if (image) {
    const base = parseHex(palette.background);
    root.style.setProperty("--app-background-image", `url("${image.dataUrl}")`);
    root.style.setProperty("--app-wallpaper-base", base ? formatHex(base) : "var(--theme-bg)");
    root.style.setProperty("--app-wallpaper-secondary", wallpaperSecondaryInk(palette));
    previewWallpaperOpacity(opacity, wallpaperTextExposure(image, palette, opacity));
  } else {
    root.classList.remove("theme-custom-background");
    for (const key of ["--app-background-image", "--app-wallpaper-base", "--app-wallpaper-secondary", "--app-wallpaper-opacity", "--app-wallpaper-text-shade"]) root.style.removeProperty(key);
  }
  const translucentWindow = preferences.translucentSidebar && (!image || opacity === 0) && !canvasWindow;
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
