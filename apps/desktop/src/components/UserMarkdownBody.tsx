import { lazy, Suspense } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Copy } from "lucide-react";
import { useTranslation } from "react-i18next";
import { writeClipboardText } from "../clipboard";
import { message } from "./message";

const Highlight = lazy(() => import("./SyntaxHighlightedCode").then(m => ({default:m.SyntaxHighlightedCode})));

// User input is passive. Never mount assistant widgets or fetch pasted image URLs.
const elements: Components = {
  img: ({alt}) => <span>{alt}</span>,
  pre: ({children}) => <>{children}</>,
  code: function Code({node, className, children}) {
    const { t } = useTranslation();
    const language = /language-([\w-]+)/.exec(className || "")?.[1] ?? "";
    if (!language && node?.position?.start.line === node?.position?.end.line) return <code>{children}</code>;
    const content = String(children).replace(/\n$/, "");
    return <div className="my-1 rounded-lg border border-border-theme bg-hover-bg">
      <div className="flex items-center justify-between px-2 py-1 text-xs text-text-secondary">
        {language || "text"}
        <button type="button" title={t("composer.copyCode")} className="p-1 hover:text-text-base"
          onClick={() => void writeClipboardText(content).then(() => message.success(t("composer.codeCopied"))).catch(e => message.error(String(e)))}>
          <Copy size={14}/>
        </button>
      </div>
      <div className="overflow-x-auto px-2 pb-2 text-[13px]">
        <Suspense fallback={<pre>{content}</pre>}><Highlight language={language} content={content}/></Suspense>
      </div>
    </div>;
  },
};

// Markdown folds consecutive blank lines. Restore gaps only between top-level
// blocks, leaving list, table and code internals to the parser.
function preserveGaps() {
  return (tree: {children: Array<{position?: {start:{line:number};end:{line:number}}; properties?: Record<string, unknown>}>}) => {
    let previous = 0;
    for (const block of tree.children) {
      if (!block.position) continue;
      const gap = block.position.start.line - previous - 1;
      if (gap > 0 && block.properties) block.properties.style = "margin-top:" + gap + "lh";
      previous = block.position.end.line;
    }
  };
}

export default function UserMarkdownBody({text, inline, onOpenUrl}: {text:string; inline:boolean; onOpenUrl:(url:string)=>void}) {
  const fragment = inline && !text.includes("\n");
  return <div className={`markdown-body user-markdown max-w-full [overflow-wrap:anywhere] [&_table]:block [&_table]:overflow-auto ${fragment ? "inline whitespace-pre-wrap [&_p]:inline" : "whitespace-normal"}`}>
    {fragment && text.match(/^\s+/)?.[0]}
    <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[preserveGaps]} components={{...elements,
      a: ({href, children}) => href && /^https?:\/\//i.test(href)
        ? <a className="text-primary underline" href={href} title={href} onClick={event => {
            event.preventDefault();
            onOpenUrl(href);
          }}>{children}</a>
        : <>{children}</>,
    }}>{text}</ReactMarkdown>
    {fragment && text.match(/\s+$/)?.[0]}
  </div>;
}
