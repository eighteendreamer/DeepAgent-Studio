import { memo } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

import {
  useMarkdownComponents,
  markdownBodyClass,
  type MarkdownTextProps,
} from "./MarkdownText.shared";

export const BasicMarkdownText = memo(function BasicMarkdownText({
  text,
  tone = "normal",
  className = "",
  onOpenUrl,
}: MarkdownTextProps) {
  const components = useMarkdownComponents(onOpenUrl);
  return (
    <div className={markdownBodyClass(tone, className)}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {text}
      </ReactMarkdown>
    </div>
  );
});
