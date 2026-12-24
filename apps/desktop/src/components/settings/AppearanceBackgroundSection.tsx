import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Info } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { Label } from "../shadcn/label";
import { Slider } from "../shadcn/slider";
import { HoverInfo } from "../ui/HoverInfo";
import { FileDropzone } from "../arc/file-dropzone/file-dropzone";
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
    <section data-appearance-part data-appearance-card className="overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-[0_1px_2px_rgba(0,0,0,0.03)]"
      aria-labelledby={`${sliderId}-title`}>
      <div className="space-y-4 p-5">
        <div className="flex items-center gap-1.5">
          <h2 id={`${sliderId}-title`} className="text-[16px] font-semibold text-text-base">{t(`${KEY}.title`)}</h2>
          <HoverInfo content={<div className="max-w-64 space-y-1 text-xs"><p>{t(`${KEY}.description`)}</p><p>{t(`${KEY}.formats`)}</p></div>}>
            <Button variant="ghost" size="icon" className="size-6 rounded-md" aria-label={t(`${KEY}.formats`)}>
              <Info className="size-3.5" aria-hidden="true" />
            </Button>
          </HoverInfo>
        </div>
        <div data-background-thumbnail>
          <FileDropzone accept={BACKGROUND_IMAGE_ACCEPT} busy={uploading}
            fileName={backgroundImage?.name} previewUrl={backgroundImage?.dataUrl}
            previewAlt={t(`${KEY}.preview`)} uploadLabel={t(`${KEY}.upload`)}
            replaceLabel={t(`${KEY}.replace`)} removeLabel={t(`${KEY}.remove`)}
            formatsLabel={t(`${KEY}.formats`)} onFile={file => void upload(file)}
            onRemove={() => save({ backgroundImage: null })} />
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
