import { useThreadText } from "./settings/appearancePreferences";
import { lazy, memo, Suspense, useState } from "react";
import type { MarkdownTextProps } from "./MarkdownText.shared";
import { MarkdownLoading } from "./MarkdownLoading";
import { createMarkdownStream } from "./streamingMarkdown";
import { CodeSurface } from "./CodeSurface";

const loadMathMarkdown = () => import("./MathMarkdownText").then(async (module) => {
  await module.loadMathMarkdownRuntime();
  return { default: module.MathMarkdownText };
});
let loadedBasic: typeof import("./BasicMarkdownText").BasicMarkdownText | undefined;
const loadBasicMarkdown = () => import("./BasicMarkdownText").then(module => {
  loadedBasic = module.BasicMarkdownText;
  return { default: loadedBasic };
});
const MathMarkdownText = lazy(loadMathMarkdown);
const LazyBasicMarkdownText = lazy(loadBasicMarkdown);

const BLOCK_MATH_PATTERN = /(^|\n)\s*\$\$|\\\[|\\begin\{/;
const INLINE_MATH_PATTERN = /(^|[\s([{])\$[^$\n]{1,240}\$($|[\s)\]},.;:!?])/;
const KATEX_EXTENSION_PATTERN = /\\\(|\\ce\{/;
const RICH_MARKDOWN_PATTERN =
  /(^|\n) {0,3}(#{1,6}\s|[-*+]\s|\d{1,9}[.)]\s|>|(?:-{3,}|=+)[ \t]*(?:\r?\n|$)|```|~~~)|[`*_~|]|\[[^\]]+\]\([^)]+\)|!\[[^\]]*]\([^)]+\)|https?:\/\//i;

function markdownBodyClass(tone: MarkdownTextProps["tone"], className: string) {
  return `markdown-body text-[15px] leading-relaxed ${
    tone === "error" ? "text-red-500" : "text-text-base"
  } ${className} prose dark:prose-invert max-w-none`;
}

function containsMath(text: string): boolean {
  return (
    BLOCK_MATH_PATTERN.test(text) ||
    INLINE_MATH_PATTERN.test(text) ||
    KATEX_EXTENSION_PATTERN.test(text)
  );
}

function containsRichMarkdown(text: string): boolean {
  return RICH_MARKDOWN_PATTERN.test(text);
}

/** Warm only renderers required by the loaded transcript, not every rich asset. */
export async function preloadMarkdownRenderers(texts: string[]): Promise<void> {
  const pending: Promise<unknown>[] = [];
  if (texts.some(containsMath)) pending.push(loadMathMarkdown());
  if (texts.some(text => !containsMath(text) && containsRichMarkdown(text))) pending.push(loadBasicMarkdown());
  await Promise.all(pending);
}

export const MarkdownText = memo(function MarkdownText(props: MarkdownTextProps) {
  const display = useThreadText(props.text);
  // A masked URL or code fence must never become a different actionable target.
  if (display !== props.text) return <PlainMarkdownText {...props} text={display} />;
  if (props.streaming && (containsRichMarkdown(props.text) || containsMath(props.text))) {
    return <StreamingMarkdown {...props} />;
  }
  return <MarkdownBlock {...props} />;
});

function StreamingMarkdown({ text, tone, className = "", onOpenUrl }: MarkdownTextProps) {
  const [split] = useState(createMarkdownStream);
  const chunks = split(text);
  return <div className={markdownBodyClass(tone, className)} data-streaming-markdown>
    {chunks.map(chunk => chunk.fence
      ? <CodeSurface key={chunk.start} language={chunk.fence.language} content={chunk.fence.content}>
          <pre className="m-0 whitespace-pre bg-transparent p-0 font-mono text-text-base"><code>{chunk.fence.content}</code></pre>
        </CodeSurface>
      : <MarkdownBlock key={chunk.start} text={chunk.text} onOpenUrl={onOpenUrl} fragment />)}
  </div>;
}

const MarkdownBlock = memo(function MarkdownBlock({
  text,
  tone = "normal",
  className = "",
  onOpenUrl,
  fragment,
  forceMarkdown,
}: MarkdownTextProps) {
  if (containsMath(text)) {
    return (
      <Suspense fallback={<MarkdownLoading />}>
        <MathMarkdownText text={text} tone={tone} className={className} onOpenUrl={onOpenUrl} fragment={fragment} />
      </Suspense>
    );
  }

  if (fragment || forceMarkdown || containsRichMarkdown(text)) {
    // Keep the component identity stable after the first streamed chunk loads.
    const BasicMarkdownText = fragment ? LazyBasicMarkdownText : loadedBasic ?? LazyBasicMarkdownText;
    return (
      <Suspense fallback={<MarkdownLoading />}>
        <BasicMarkdownText text={text} tone={tone} className={className} onOpenUrl={onOpenUrl} fragment={fragment} />
      </Suspense>
    );
  }

  return <PlainMarkdownText text={text} tone={tone} className={className} />;
});

const PlainMarkdownText = memo(function PlainMarkdownText({
  text,
  tone = "normal",
  className = "",
}: MarkdownTextProps) {
  return (
    <div className={markdownBodyClass(tone, className)}>
      <span className="whitespace-pre-wrap break-words">{text}</span>
    </div>
  );
});
