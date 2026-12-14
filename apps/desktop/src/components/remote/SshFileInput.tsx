import { FolderOpen } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { isTauri, pickSshIdentityFile } from "../../api";
import { Button } from "../shadcn/arc/button";
import { Input } from "../shadcn/arc/input";

export function SshFileInput({ id, kind, value, placeholder, disabled, onChange }: {
  id: string;
  kind: "identity" | "certificate" | "known_hosts" | "xauthority";
  disabled?: boolean;
  value: string;
  placeholder: string;
  onChange: (path: string) => void;
}) {
  const { t } = useTranslation();
  const [error, setError] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const field = input.current;
    if (!field) return;
    const showFilename = () => {
      if (field !== document.activeElement) field.scrollLeft = field.scrollWidth;
    };
    showFilename();
    const observer = new ResizeObserver(showFilename);
    observer.observe(field);
    return () => observer.disconnect();
  }, [value]);
  const select = async () => {
    setError(false);
    try {
      if (!isTauri()) return setError(true);
      const path = await pickSshIdentityFile(kind);
      if (path) onChange(path);
    } catch {
      setError(true);
    }
  };

  return <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
    <Input ref={input} id={id} disabled={disabled} value={value} placeholder={placeholder} title={value || placeholder}
      spellCheck={false} autoComplete="off" className="min-w-0"
      onChange={(event) => { setError(false); onChange(event.target.value); }} />
    <Button type="button" variant="secondary" disabled={disabled} onClick={select}
      aria-label={`${t("settings.connections.browse")} · ${placeholder}`}>
      <FolderOpen size={15} aria-hidden="true" />
      {t("settings.connections.browse")}
    </Button>
    {error && <p role="alert" className="col-span-2 text-xs text-red-500">{t("settings.connections.pickerError")}</p>}
  </div>;
}
