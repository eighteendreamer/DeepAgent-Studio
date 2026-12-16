import { lazy, Suspense, useMemo } from "react";
import type { ComponentProps } from "react";
import type { ExtraProps } from "react-markdown";

import { SiteCardBlock } from "./SiteCardBlock";
import { SlashPanelBlock } from "./SlashPanelBlock";
import { isFileReference, resolveMessageTarget } from "./messageTargets";
import { renderMarkdownLink } from "./MarkdownLink";
import { ImagePreviewTrigger } from "./ImagePreviewTrigger";
import { Button } from "./shadcn/button";
import { MarkdownTable } from "./MarkdownTable";

const EChartsBlock = lazy(() =>
  import("./EChartsBlock").then((module) => ({ default: module.EChartsBlock })),
);
const MermaidBlock = lazy(() =>
  import("./MermaidBlock").then((module) => ({ default: module.MermaidBlock })),
);
const SyntaxHighlightedCode = lazy(() =>
  import("./SyntaxHighlightedCode").then((module) => ({ default: module.SyntaxHighlightedCode })),
);

export interface MarkdownTextProps {
  text: string;
  tone?: "normal" | "error";
  className?: string;
  /** Explicit message navigation: web URLs or file references. */
  onOpenUrl?: (url: string) => void;
}

export function markdownBodyClass(tone: MarkdownTextProps["tone"], className: string) {
  return `markdown-body text-[15px] leading-relaxed ${
    tone === "error" ? "text-red-500" : "text-text-base"
  } ${className} prose dark:prose-invert max-w-none`;
}

export function useMarkdownComponents(onOpenUrl?: (url: string) => void) {
  // react-markdown uses these callbacks as component types. Recreating them
  // when text grows remounts otherwise unchanged tables, code, and widgets.
  return useMemo(() => createMarkdownComponents(onOpenUrl), [onOpenUrl]);
}

function createMarkdownComponents(onOpenUrl?: (url: string) => void) {
  return {
    code({ node, inline, className, children, ...props }: any) {
      const match = /language-(\w+(?:-\w+)*)/.exec(className || "");
      const language = match ? match[1] : "";
      const content = String(children).replace(/\n$/, "");
      const startLine = node?.position?.start?.line;
      const endLine = node?.position?.end?.line;
      const isInlineCode =
        inline === true ||
        (!language &&
          !content.includes("\n") &&
          typeof startLine === "number" &&
          typeof endLine === "number" &&
          startLine === endLine);

      if (!isInlineCode && language === "echarts") {
        return (
          <Suspense fallback={<div className="my-3 h-[350px] w-full animate-pulse rounded-lg bg-gray-100" />}>
            <EChartsBlock content={content} />
          </Suspense>
        );
      }
      if (!isInlineCode && language === "mermaid") {
        return (
          <Suspense fallback={<div role="status" className="my-3 text-text-secondary">正在加载图表…</div>}>
            <MermaidBlock content={content} />
          </Suspense>
        );
      }
      if (!isInlineCode && language === "site-card") {
        return <SiteCardBlock content={content} />;
      }
      if (!isInlineCode && language === "slash-panel") {
        return <SlashPanelBlock content={content} />;
      }

      if (isInlineCode && onOpenUrl && isFileReference(content)) {
        return <Button variant="ghost" onClick={() => onOpenUrl(content)}
          title={`打开 ${content}`} className="h-auto max-w-full rounded-md border border-border-theme px-1.5 py-0 text-left align-baseline font-mono text-[0.92em] text-blue-600 hover:underline">
          <span className="min-w-0">{children}</span>
        </Button>;
      }
      return !isInlineCode ? (
        <div className="markdown-code-surface relative mb-4 mt-2 overflow-hidden rounded-lg border border-border-theme bg-hover-bg">
          <div className="flex items-center justify-between border-b border-border-theme px-4 py-1.5 text-xs text-text-secondary">
            <span className="font-mono lowercase">{language || "text"}</span>
          </div>
          <div className="overflow-x-auto p-4 pt-2 text-[13px]">
            <Suspense
              fallback={
                <pre className="m-0 whitespace-pre-wrap bg-transparent p-0 font-mono text-text-base">
                  {content}
                </pre>
              }
            >
              <SyntaxHighlightedCode language={language} content={content} />
            </Suspense>
          </div>
        </div>
      ) : (
        <code
          className="markdown-inline-code rounded-md border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[0.92em] font-mono text-slate-700 dark:border-slate-600 dark:bg-slate-800/40 dark:text-slate-100"
          {...props}
        >
          {children}
        </code>
      );
    },
    pre({ children }: any) {
      // Fenced blocks provide their own surface, including charts and code <pre>.
      return <>{children}</>;
    },
    table({ node, children, ...props }: any) {
      return <MarkdownTable {...props} sourceStart={node?.position?.start?.offset} sourceEnd={node?.position?.end?.offset}>{children}</MarkdownTable>;
    },
    thead({ children, ...props }: any) {
      return (
        <thead {...props}>
          {children}
        </thead>
      );
    },
    tbody({ children, ...props }: any) {
      return (
        <tbody className="divide-y divide-gray-100 dark:divide-gray-700/50 bg-transparent" {...props}>
          {children}
        </tbody>
      );
    },
    tr({ children, ...props }: any) {
      return (
        <tr className="bg-transparent m-0 p-0" {...props}>
          {children}
        </tr>
      );
    },
    th({ children, ...props }: any) {
      return (
        <th className="px-4 py-3 font-semibold m-0 bg-slate-50 border-b border-gray-200 dark:bg-slate-800/40 dark:border-gray-700/50 text-slate-900 dark:text-slate-100" {...props}>
          {children}
        </th>
      );
    },
    td({ children, ...props }: any) {
      return (
        <td className="px-4 py-3 border-0 m-0" {...props}>
          {children}
        </td>
      );
    },
    p({ node, children }: ComponentProps<"p"> & ExtraProps) {
      const items = node?.children.filter(item => {
        if (item.type === "text") return item.value.trim().length > 0;
        return item.type !== "element" || item.tagName !== "br";
      });
      if (items && items.length > 1 && items.every(item => item.type === "element" && item.tagName === "img")) {
        return (
          <p data-image-group className="flex flex-wrap items-start gap-x-3 gap-y-9 [&_br]:hidden [&_img]:my-0 [&_img]:max-h-40 [&_img]:max-w-full [&_button:has(img)]:ring-1 [&_button:has(img)]:ring-border-theme">
            {children}
          </p>
        );
      }
      return <p>{children}</p>;
    },
    img({ src, alt }: ComponentProps<"img">) {
      if (!src || typeof src !== "string") return <>{alt}</>;
      if (isFileReference(src)) return renderMarkdownLink(src, alt || src.split("/").pop(), onOpenUrl);
      const target = resolveMessageTarget(src);
      if (target?.kind !== "web") return <>{alt}</>;
      return <ImagePreviewTrigger src={target.url} alt={alt ?? ""} triggerClassName="max-w-full justify-center rounded-lg"
        imageClassName="my-2 max-h-[400px] w-auto object-contain" />;
    },
    a({ children, href }: ComponentProps<"a">) {
      return renderMarkdownLink(href, children, onOpenUrl);
    },
  };
}
