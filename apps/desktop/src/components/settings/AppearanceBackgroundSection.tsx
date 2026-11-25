import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Info, Trash2, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { Label } from "../shadcn/label";
import { Slider } from "../shadcn/slider";
import { Input } from "../shadcn/input";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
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
  const fileInput = useRef<HTMLInputElement>(null);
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
        <div data-background-thumbnail>
            <Input ref={fileInput} type="file" accept={BACKGROUND_IMAGE_ACCEPT} className="hidden"
              tabIndex={-1} aria-label={t(`${KEY}.upload`)} disabled={uploading}
              onChange={event => { const file = event.currentTarget.files?.[0]; event.currentTarget.value = ""; void upload(file); }} />
            <FileDropzone accept={BACKGROUND_IMAGE_ACCEPT} busy={uploading} inputRef={fileInput}
              onOpen={() => fileInput.current?.click()}
              fileName={backgroundImage?.name} previewUrl={backgroundImage?.dataUrl}
              previewAlt={t(`${KEY}.preview`)} uploadLabel={t(`${KEY}.upload`)}
              replaceLabel={t(`${KEY}.replace`)} removeLabel={t(`${KEY}.remove`)}
              formatsLabel={t(`${KEY}.formats`)} onFile={file => void upload(file)}
              onRemove={() => save({ backgroundImage: null })}
              preview={backgroundImage ? <ImagePreviewTrigger src={backgroundImage.dataUrl} alt={t(`${KEY}.preview`)}
                triggerClassName="h-full w-full rounded-xl focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary"
                imageClassName="background-image-preview h-full w-full object-cover" /> : undefined}
              actions={backgroundImage ? <div className="pointer-events-auto flex shrink-0 gap-1 rounded-lg bg-black/30 p-1">
                <Button variant="ghost" size="icon" className="size-7 rounded-md text-white hover:bg-white/20 hover:text-white"
                  disabled={uploading} aria-label={t(`${KEY}.replace`)} onClick={event => { event.stopPropagation(); fileInput.current?.click(); }}>
                  <Upload className="size-3.5" aria-hidden="true" />
                </Button>
                <Button variant="ghost" size="icon" className="size-7 rounded-md text-white hover:bg-white/20 hover:text-red-200"
                  disabled={uploading} aria-label={t(`${KEY}.remove`)} onClick={event => { event.stopPropagation(); save({ backgroundImage: null }); }}>
                  <Trash2 className="size-3.5" aria-hidden="true" />
                </Button>
              </div> : undefined}
              emptyAction={!backgroundImage ? <Button variant="ghost" disabled={uploading} onClick={event => { event.stopPropagation(); fileInput.current?.click(); }}
                aria-label={t(`${KEY}.upload`)} className="h-auto rounded-lg border border-dashed border-border-theme px-3 py-1.5 text-xs">
                {t(`${KEY}.${uploading ? "processing" : "upload"}`)}
              </Button> : undefined} />
            <div className="hidden" aria-hidden="true">
              {backgroundImage && <HoverInfo content={t(`${KEY}.preview`)}><ImagePreviewTrigger src={backgroundImage.dataUrl} alt={t(`${KEY}.preview`)} /></HoverInfo>}
              {backgroundImage ? <>
                <HoverInfo content={t(`${KEY}.replace`)}><Button variant="ghost" aria-label={t(`${KEY}.replace`)} disabled={uploading}
                  onClick={() => fileInput.current?.click()} /></HoverInfo>
                <HoverInfo content={t(`${KEY}.remove`)}><Button variant="ghost" aria-label={t(`${KEY}.remove`)} disabled={uploading}
                  onClick={() => save({ backgroundImage: null })} /></HoverInfo>
              </> : <Button variant="ghost" aria-label={t(`${KEY}.upload`)} disabled={uploading}
                onClick={() => fileInput.current?.click()} />}
            </div>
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
