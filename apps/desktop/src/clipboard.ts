import i18n from "./i18n";

export async function writeClipboardText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) { await navigator.clipboard.writeText(text); return; }
  copyTextViaSelection(text);
}

export function copySelection(): void {
  if (!document.execCommand("copy")) throw new Error(i18n.t("plugins.files.copyError"));
}

export async function copyMessageText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    copyTextViaSelection(text);
  }
}

export function copyTextViaSelection(text: string): void {
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  try {
    textarea.select();
    copySelection();
  } finally { textarea.remove(); }
}

/** Preserve both representations; never report rich copying after text-only fallback. */
export async function writeClipboardHtml(html: string, text: string): Promise<void> {
  if (navigator.clipboard?.write && typeof ClipboardItem !== "undefined") {
    try {
      await navigator.clipboard.write([new ClipboardItem({
        "text/html": new Blob([html], { type: "text/html" }),
        "text/plain": new Blob([text], { type: "text/plain" }),
      })]);
      return;
    } catch { /* Older WebViews may support the legacy rich copy event instead. */ }
  }
  let copied = false;
  const onCopy = (event: ClipboardEvent) => {
    if (!event.clipboardData) return;
    event.clipboardData.setData("text/html", html);
    event.clipboardData.setData("text/plain", text);
    event.preventDefault();
    copied = true;
  };
  document.addEventListener("copy", onCopy);
  try {
    if (!document.execCommand("copy") || !copied) throw new Error(i18n.t("desktopHost.copyTable"));
  } finally { document.removeEventListener("copy", onCopy); }
}
