import { useEffect, useId, useMemo, useRef, useState } from "react";
import { ImagePlus, Info, LoaderCircle, Trash2, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Slider } from "../shadcn/slider";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
import { HoverInfo } from "../ui/HoverInfo";
import { useThemeContext } from "../../theme/ThemeProvider";
import {
  BACKGROUND_IMAGE_ACCEPT,
  BackgroundImageError,
  MAX_BACKGROUND_STRENGTH,
  prepareBackgroundImage,
  previewWallpaperOpacity,
  wallpaperOpacity,
  wallpaperTextExposure,
} from "../../theme/themeBackground";
import type { ThemePreferences } from "../../theme/themeTypes";

const KEY = "settings.appearance.wallpaper";

export function AppearanceBackgroundSection() {
  const { t } = useTranslation();
  const { state, activePalette, updatePreferences } = useThemeContext();
  const { backgroundImage, backgroundStrength } = state.preferences;
  const exposure = useMemo(() => wallpaperTextExposure(backgroundImage, activePalette, wallpaperOpacity(backgroundStrength)),
    [backgroundImage, activePalette, backgroundStrength]);
  const [draftStrength, setDraftStrength] = useState<number | null>(null);
  const strength = draftStrength ?? backgroundStrength;
  const savedOpacity = wallpaperOpacity(backgroundStrength);
  const lastSaved = useRef({ opacity: savedOpacity, exposure });
  lastSaved.current = { opacity: savedOpacity, exposure };
  const [uploading, setUploading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const uploadRevision = useRef(0);
  const sliderId = useId();

  useEffect(() => {
    setDraftStrength(null);
  }, [backgroundImage, backgroundStrength, exposure]);
  useEffect(() => () => previewWallpaperOpacity(lastSaved.current.opacity, lastSaved.current.exposure), []);
  useEffect(() => () => { uploadRevision.current++; }, []);

  const save = (patch: Partial<ThemePreferences>): boolean => {
    try {
      updatePreferences(patch);
      setError(null);
      return true;
    } catch (failure) {
      setError(t(`${KEY}.saveFailed`, {
        reason: failure instanceof Error ? failure.message : String(failure),
      }));
      return false;
    }
  };

  const upload = async (file: File | undefined) => {
    if (!file || uploading) return;
    const revision = ++uploadRevision.current;
    setUploading(true);
    setError(null);
    try {
      const image = await prepareBackgroundImage(file);
      if (revision === uploadRevision.current) save({ backgroundImage: image });
    } catch (failure) {
      if (revision !== uploadRevision.current) return;
      setError(failure instanceof BackgroundImageError
        ? t(`${KEY}.errors.${failure.code}`)
        : t(`${KEY}.uploadFailed`, {
          reason: failure instanceof Error ? failure.message : String(failure),
        }));
    } finally {
      if (revision === uploadRevision.current) setUploading(false);
    }
  };

  return (
    <section data-appearance-part className="mb-6 overflow-hidden rounded-xl border border-border-theme bg-elevated-bg shadow-sm"
      aria-labelledby={`${sliderId}-title`}>
      <div className="space-y-4 p-4">
        <div className="flex items-center gap-1.5">
          <h2 id={`${sliderId}-title`} className="text-[15px] font-medium text-text-base">{t(`${KEY}.title`)}</h2>
          <HoverInfo content={<div className="max-w-64 space-y-1 text-xs"><p>{t(`${KEY}.description`)}</p><p>{t(`${KEY}.formats`)}</p></div>}>
            <Button variant="ghost" size="icon" className="size-6 rounded-md" aria-label={t(`${KEY}.formats`)}>
              <Info className="size-3.5" aria-hidden="true" />
            </Button>
          </HoverInfo>
        </div>
        <div data-background-thumbnail className="group/wallpaper relative h-44 w-full overflow-hidden rounded-lg border border-border-theme bg-ui-tint sm:h-52">
          <Input ref={fileInput} type="file" accept={BACKGROUND_IMAGE_ACCEPT} className="hidden"
            tabIndex={-1} aria-label={t(`${KEY}.upload`)} disabled={uploading}
            onChange={event => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              void upload(file);
            }} />
          {backgroundImage ? <>
            <HoverInfo content={<div className="max-w-64 space-y-1 break-words text-xs"><p>{t(`${KEY}.preview`)}</p><p>{backgroundImage.name}</p></div>}>
              <span className="block h-full w-full">
                <ImagePreviewTrigger src={backgroundImage.dataUrl} alt={t(`${KEY}.preview`)}
                  triggerClassName="h-full w-full rounded-lg focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary"
                  imageClassName="background-image-preview h-full w-full object-cover" />
              </span>
            </HoverInfo>
            <div className="absolute bottom-2 right-2 flex gap-1 rounded-md bg-elevated-bg p-1 opacity-0 shadow-sm transition-opacity group-hover/wallpaper:opacity-100 group-focus-within/wallpaper:opacity-100 [@media(hover:none)]:opacity-100">
              <HoverInfo content={t(`${KEY}.${uploading ? "processing" : "replace"}`)}>
                <Button variant="ghost" size="icon" className="size-7 rounded" disabled={uploading}
                  aria-label={t(`${KEY}.replace`)} onClick={() => fileInput.current?.click()}>
                  {uploading ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" />
                    : <Upload className="size-3.5" aria-hidden="true" />}
                </Button>
              </HoverInfo>
              <HoverInfo content={t(`${KEY}.remove`)}>
                <Button variant="ghost" size="icon" className="size-7 rounded hover:text-red-500" disabled={uploading}
                  aria-label={t(`${KEY}.remove`)} onClick={() => save({ backgroundImage: null })}>
                  <Trash2 className="size-3.5" aria-hidden="true" />
                </Button>
              </HoverInfo>
            </div>
          </> : <HoverInfo content={t(`${KEY}.formats`)}>
            <Button variant="ghost" disabled={uploading} onClick={() => fileInput.current?.click()}
              aria-label={t(`${KEY}.upload`)} className="h-full w-full flex-col gap-2 rounded-lg border border-dashed border-border-theme text-xs">
              {uploading ? <LoaderCircle className="size-5 animate-spin" aria-hidden="true" />
                : <ImagePlus className="size-5" aria-hidden="true" />}
              {t(`${KEY}.${uploading ? "processing" : "upload"}`)}
            </Button>
          </HoverInfo>}
        </div>
        <div className="border-t border-border-theme pt-4">
          <div className="mb-3 flex items-center justify-between gap-4">
            <Label htmlFor={sliderId} className="text-[13px] text-text-base">{t(`${KEY}.strength`)}</Label>
            <output htmlFor={sliderId} className="text-[12px] tabular-nums text-text-secondary">{strength}%</output>
          </div>
          <Slider min={0} max={MAX_BACKGROUND_STRENGTH} step={1} value={[strength]} disabled={!backgroundImage || uploading}
            className="background-strength-slider"
            thumbProps={{ id: sliderId, "aria-label": t(`${KEY}.strength`), "aria-valuetext": `${strength}%` }}
            onValueChange={([value]) => {
              setDraftStrength(value);
              const opacity = wallpaperOpacity(value);
              previewWallpaperOpacity(opacity, wallpaperTextExposure(backgroundImage, activePalette, opacity));
            }}
            onValueCommit={([value]) => {
              if (!save({ backgroundStrength: value })) previewWallpaperOpacity(savedOpacity, exposure);
              setDraftStrength(null);
            }} />
          <p className="mt-3 text-[12px] leading-relaxed text-text-secondary">
            {t(`${KEY}.strengthHint`)}
          </p>
        </div>
        {error && <p role="alert" className="text-[12px] leading-relaxed text-red-500">{error}</p>}
      </div>
    </section>
  );
}
