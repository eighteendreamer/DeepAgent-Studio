import { memo, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import { markdownUrlTransform } from "./MarkdownLink";
import remarkGfm from "remark-gfm";
import { MarkdownTable, MarkdownTableSource } from "./MarkdownTable";
import { tableBatches } from "./streamingMarkdown";

import {
  useMarkdownComponents,
  markdownBodyClass,
  type MarkdownTextProps,
} from "./MarkdownText.shared";

const TableRows = memo(function TableRows({ text, first, onOpenUrl }: MarkdownTextProps & { first: boolean }) {
  const components = useMarkdownComponents(onOpenUrl);
  return <ReactMarkdown remarkPlugins={[remarkGfm]} urlTransform={markdownUrlTransform}
    components={{
      ...components,
      table: ({ children }: { children?: ReactNode }) => <>{children}</>,
      thead: first ? components.thead : () => null,
    }}>{text}</ReactMarkdown>;
});

export const BasicMarkdownText = memo(function BasicMarkdownText({
  text,
  tone = "normal",
  className = "",
  onOpenUrl,
  fragment,
}: MarkdownTextProps) {
  const components = useMarkdownComponents(onOpenUrl);
  const batches = fragment && tableBatches(text);
  const body = (
    <MarkdownTableSource.Provider value={text}>
      {batches ? <MarkdownTable sourceStart={0} sourceEnd={text.trimEnd().length}>
        {batches.map((batch, index) => <TableRows key={index} text={batch} first={index === 0} onOpenUrl={onOpenUrl} />)}
      </MarkdownTable> : <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}
        urlTransform={markdownUrlTransform}>{text}</ReactMarkdown>}
    </MarkdownTableSource.Provider>
  );
  return fragment ? body : <div className={markdownBodyClass(tone, className)}>{body}</div>;
});
