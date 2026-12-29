import { useRef } from "react";
import { Textarea, type TextareaProps } from "../shadcn/textarea";
import { cn } from "../shadcn/utils";

type NumberedTextareaProps = Omit<TextareaProps, "onScroll" | "style"> & {
  value: string;
  variant: "json" | "script";
};

export function NumberedTextarea({ variant, value, className, ...props }: NumberedTextareaProps) {
  const gutter = useRef<HTMLDivElement>(null);
  const lines = value.split(/\r\n?|\n/);
  const json = variant === "json";
  const extraDigits = Math.max(0, String(lines.length).length - 2);
  const metrics = {
    fontFamily: "var(--code-font, ui-monospace, monospace)",
    fontSize: json ? 14 : 13,
    lineHeight: json ? "24px" : "18px",
    paddingBlock: json ? 20 : 15,
    paddingLeft: `calc(${json ? 50 : 47}px + ${extraDigits}ch)`,
    paddingRight: json ? 20 : 15,
  };
  const wrap = "whitespace-pre-wrap break-words [scrollbar-gutter:stable]";

  // Match native soft wraps without placing line numbers in the editable text.
  return <div className="relative min-w-0">
    <Textarea {...props} value={value} className={cn(wrap, className)} style={metrics}
      onScroll={event => { if (gutter.current) gutter.current.scrollTop = event.currentTarget.scrollTop; }} />
    <div aria-hidden ref={gutter} style={metrics}
      className={cn(wrap, "pointer-events-none invisible absolute inset-0 select-none overflow-hidden border border-transparent")}>
      {lines.map((line, index) => <div className="relative min-h-[1lh]" key={index}>
        <span className="visible absolute right-[calc(100%+16px)] top-0 text-right tabular-nums text-text-secondary">{index + 1}</span>
        {line}
      </div>)}
    </div>
  </div>;
}
