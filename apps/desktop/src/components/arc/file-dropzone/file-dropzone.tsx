import { useRef, useState, type DragEvent, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { ImagePlus, LoaderCircle, Trash2, Upload } from "lucide-react";
import { Button } from "../../shadcn/button";
import { ImagePreviewTrigger } from "../../ImagePreviewTrigger";

interface FileDropzoneProps {
  accept: string;
  disabled?: boolean;
  busy?: boolean;
  fileName?: string;
  previewUrl?: string;
  previewAlt: string;
  uploadLabel: string;
  replaceLabel: string;
  removeLabel: string;
  formatsLabel: string;
  onFile: (file: File) => void;
  onRemove: () => void;
  inputRef?: Ref<HTMLInputElement>;
  preview?: ReactNode;
  actions?: ReactNode;
  emptyAction?: ReactNode;
  onOpen?: () => void;
}

export function FileDropzone({
  accept, disabled = false, busy = false, fileName, previewUrl, previewAlt,
  uploadLabel, replaceLabel, removeLabel, formatsLabel, onFile, onRemove,
  inputRef, preview, actions, emptyAction, onOpen,
}: FileDropzoneProps) {
  const internalInputRef = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);
  const choose = () => { if (!disabled && !busy) (onOpen ?? (() => internalInputRef.current?.click()))(); };
  const handleFiles = (files: FileList | File[]) => {
    const file = files[0];
    if (file) onFile(file);
  };
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Enter" || event.key === " ") { event.preventDefault(); choose(); }
  };
  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    if (!disabled && !busy) handleFiles(event.dataTransfer.files);
  };
  const hasPreview = Boolean(previewUrl);
  return (
    <div
      className={`group/file-dropzone relative h-52 overflow-hidden rounded-xl border transition-colors ${
        dragging ? "border-primary bg-primary/10" : "border-dashed border-border-theme bg-ui-tint"
      } ${disabled || busy ? "cursor-default opacity-70" : "cursor-pointer"}`}
      role="button"
      tabIndex={disabled || busy ? -1 : 0}
      aria-label={hasPreview ? replaceLabel : uploadLabel}
      onClick={choose}
      onKeyDown={handleKeyDown}
      onDragEnter={(event) => { event.preventDefault(); if (!disabled && !busy) setDragging(true); }}
      onDragOver={(event) => event.preventDefault()}
      onDragLeave={() => setDragging(false)}
      onDrop={handleDrop}
    >
      {!inputRef && <input ref={internalInputRef} type="file" accept={accept} className="hidden" disabled={disabled || busy}
        tabIndex={-1} onChange={(event) => { handleFiles(event.currentTarget.files ?? []); event.currentTarget.value = ""; }} />
      }
      {hasPreview ? (
        <>
          {preview ?? <ImagePreviewTrigger src={previewUrl!} alt={previewAlt}
            triggerClassName="h-full w-full rounded-xl focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary"
            imageClassName="h-full w-full object-cover" />}
          <div className="pointer-events-none absolute inset-x-0 bottom-0 flex items-end justify-between gap-3 bg-gradient-to-t from-black/65 to-transparent px-3 pb-3 pt-10 text-white">
            <span className="min-w-0 truncate text-xs">{fileName}</span>
            {actions ?? <div className="pointer-events-auto flex shrink-0 gap-1 rounded-lg bg-black/30 p-1">
              <Button variant="ghost" size="icon" className="size-7 rounded-md text-white hover:bg-white/20 hover:text-white"
                disabled={disabled || busy} aria-label={replaceLabel} onClick={(event) => { event.stopPropagation(); choose(); }}>
                {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Upload className="size-3.5" />}
              </Button>
              <Button variant="ghost" size="icon" className="size-7 rounded-md text-white hover:bg-white/20 hover:text-red-200"
                disabled={disabled || busy} aria-label={removeLabel} onClick={(event) => { event.stopPropagation(); onRemove(); }}>
                <Trash2 className="size-3.5" />
              </Button>
            </div>}
          </div>
        </>
      ) : (
        <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
          <div className="flex size-11 items-center justify-center rounded-xl border border-border-theme bg-elevated-bg text-text-secondary shadow-sm">
            {busy ? <LoaderCircle className="size-5 animate-spin" /> : <ImagePlus className="size-5" />}
          </div>
          {emptyAction ?? <strong className="text-sm font-medium text-text-base">{busy ? replaceLabel : uploadLabel}</strong>}
          <span className="text-xs text-text-secondary">{formatsLabel}</span>
        </div>
      )}
    </div>
  );
}
