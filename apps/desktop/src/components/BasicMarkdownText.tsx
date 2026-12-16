import { memo } from "react";
import ReactMarkdown from "react-markdown";
import { markdownUrlTransform } from "./MarkdownLink";
import remarkGfm from "remark-gfm";
import { MarkdownTableSource } from "./MarkdownTable";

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
      <MarkdownTableSource.Provider value={text}>
        <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}
          urlTransform={markdownUrlTransform}>
          {text}
        </ReactMarkdown>
      </MarkdownTableSource.Provider>
    </div>
  );
});
