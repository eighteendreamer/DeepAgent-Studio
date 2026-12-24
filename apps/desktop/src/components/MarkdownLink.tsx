import { HoverInfo } from "./ui/HoverInfo";
import type { ReactNode } from "react";
import { Atom, FileCode2, FileText, ImageIcon, Sheet } from "lucide-react";
import { defaultUrlTransform } from "react-markdown";
import { fileReferencePath, isFileReference, resolveMessageTarget } from "./messageTargets";

type Open = (value: string) => void;

// The custom links and images below handle drive letters without navigating the webview.
export function markdownUrlTransform(value: string, key: string) {
  if ((key === "href" || key === "src") && isFileReference(value)) return value;
  return defaultUrlTransform(value);
}

function fileIcon(href: string) {
  const ext = fileReferencePath(href).split(".").pop()?.toLowerCase();
  switch (ext) {
    case "tsx": case "jsx": return Atom;
    case "png": case "jpg": case "jpeg": case "webp": case "gif": case "svg": return ImageIcon;
    case "csv": case "xlsx": case "xls": return Sheet;
    case "ts": case "js": case "rs": case "py": case "css": case "html": return FileCode2;
    default: return FileText;
  }
}

// Never let the webview navigate to local paths. The host resolves them on click.
export function renderMarkdownLink(href: string | undefined, children: ReactNode, open?: Open) {
  if (!href) return <>{children}</>;
  if (isFileReference(href)) {
    const Icon = fileIcon(href);
    const label = <><Icon aria-hidden size="1em" className="mr-1 inline-block align-[-0.14em]" />{children}</>;
    const style = "text-blue-600 dark:text-blue-400 font-medium [overflow-wrap:anywhere]";
    return <HoverInfo content={<span>{href}</span>}>{open ? (
      <button type="button" data-file-reference onClick={event => {
        event.preventDefault();
        open(href);
      }} className={style + " inline max-w-full cursor-pointer text-left align-baseline hover:underline"}>{label}</button>
    ) : <span className={style}>{label}</span>}</HoverInfo>;
  }
  const target = resolveMessageTarget(href);
  if (target?.kind !== "web") return <>{children}</>;
  return <HoverInfo content={target.url}><a href={target.url} target={open ? undefined : "_blank"} rel="noreferrer"
    className="text-blue-600 dark:text-blue-400 hover:underline"
    onClick={event => {
      if (!open) return;
      event.preventDefault();
      open(target.url);
    }}>{children}</a></HoverInfo>;
}
