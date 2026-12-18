import { memo, useEffect, useState, type ComponentPropsWithoutRef, type CSSProperties } from "react";
import { PrismLight as SyntaxHighlighter } from "react-syntax-highlighter";
import { vs, vscDarkPlus } from "react-syntax-highlighter/dist/esm/styles/prism";
import { useThemeContext } from "../theme/ThemeProvider";
import styles from "./SyntaxHighlightedCode.module.css";
import { highlightCode, type CodeToken } from "./highlightCode";
import bash from "react-syntax-highlighter/dist/esm/languages/prism/bash";
import c from "react-syntax-highlighter/dist/esm/languages/prism/c";
import cpp from "react-syntax-highlighter/dist/esm/languages/prism/cpp";
import css from "react-syntax-highlighter/dist/esm/languages/prism/css";
import go from "react-syntax-highlighter/dist/esm/languages/prism/go";
import java from "react-syntax-highlighter/dist/esm/languages/prism/java";
import javascript from "react-syntax-highlighter/dist/esm/languages/prism/javascript";
import json from "react-syntax-highlighter/dist/esm/languages/prism/json";
import jsx from "react-syntax-highlighter/dist/esm/languages/prism/jsx";
import markup from "react-syntax-highlighter/dist/esm/languages/prism/markup";
import python from "react-syntax-highlighter/dist/esm/languages/prism/python";
import rust from "react-syntax-highlighter/dist/esm/languages/prism/rust";
import sql from "react-syntax-highlighter/dist/esm/languages/prism/sql";
import tsx from "react-syntax-highlighter/dist/esm/languages/prism/tsx";
import typescript from "react-syntax-highlighter/dist/esm/languages/prism/typescript";
import toml from "react-syntax-highlighter/dist/esm/languages/prism/toml";
import yaml from "react-syntax-highlighter/dist/esm/languages/prism/yaml";

const LANGUAGES = {
  bash,
  shell: bash,
  sh: bash,
  c,
  cpp,
  css,
  go,
  java,
  javascript,
  js: javascript,
  json,
  jsx,
  html: markup,
  markup,
  python,
  py: python,
  rust,
  rs: rust,
  sql,
  tsx,
  typescript,
  ts: typescript,
  toml,
  yaml,
  yml: yaml,
};

Object.entries(LANGUAGES).forEach(([name, grammar]) => {
  SyntaxHighlighter.registerLanguage(name, grammar);
});

// PrismLight registers the grammar's own name; the first argument is ignored.
// Normalize file extensions explicitly so aliases such as .rs also highlight.
const LANGUAGE_ALIASES: Record<string, string> = {
  shell: "bash", sh: "bash", js: "javascript", mjs: "javascript", cjs: "javascript",
  html: "markup", htm: "markup", xml: "markup", svg: "markup",
  py: "python", rs: "rust", ts: "typescript", yml: "yaml",
};

// Local Prism mapping based on the published Vercel Geist Code Block colors.
const VERCEL_DARK = {
  'code[class*="language-"]': { color: "var(--theme-fg)" },
  'pre[class*="language-"]': { color: "var(--theme-fg)" },
  comment: { color: "var(--theme-text-secondary)" },
  keyword: { color: "#FF518D" },
  string: { color: "#00CA52" },
  "attr-value": { color: "#00CA52" },
  boolean: { color: "#00CA52" },
  number: { color: "#00CA52" },
  constant: { color: "#00CA52" },
  variable: { color: "#00CA52" },
  tag: { color: "#00CA52" },
  "class-name": { color: "#00CA52" },
  selector: { color: "#00CA52" },
  function: { color: "#C472FB" },
  "attr-name": { color: "#C472FB" },
  regex: { color: "#C472FB" },
  property: { color: "#FF5E63" },
  entity: { color: "#FF5E63" },
  inserted: { color: "var(--theme-diff-added, #50A8FF)" },
  deleted: { color: "var(--theme-diff-removed, #FF5E63)" },
};

export type CodeTheme = "light" | "dark";

// Explicit overrides still apply to surfaces that pin their own background,
// such as the light remote file preview.
function useActiveCodeStyle(override?: CodeTheme) {
  const { activePalette, activeIsDark } = useThemeContext();
  if (override) return override === "dark" ? vscDarkPlus : vs;
  if (activePalette.codeThemeId === "vercel") return VERCEL_DARK;
  if (activePalette.codeThemeId === "codex") return vs;
  return activeIsDark ? vscDarkPlus : vs;
}

function ThemedCodeTag({ style, ...props }: ComponentPropsWithoutRef<"code">) {
  return <code {...props} style={{ ...style, fontFamily: "inherit" }} />;
}

export const ChatCode = memo(function ChatCode({ language, content }: { language: string; content: string }) {
  const theme: Record<string, CSSProperties> = useActiveCodeStyle();
  const grammar = LANGUAGE_ALIASES[language] ?? language;
  const [result, setResult] = useState<{ grammar: string; content: string; tokens: CodeToken[] }>();
  useEffect(() => {
    if (!grammar || grammar === "text" || !content || content.length > 128 * 1024) return;
    return highlightCode(grammar, content, tokens => setResult({ grammar, content, tokens }));
  }, [grammar, content]);
  const tokens = result?.grammar === grammar && result.content === content ? result.tokens : null;
  return <div className={styles.root} style={{ whiteSpace: "pre", fontFamily: "var(--code-font, monospace)" }}>
    <ThemedCodeTag className={`language-${grammar}`} style={{ color: theme['code[class*="language-"]']?.color }}>
      {tokens ? tokens.map(([text, classes], index) => {
        if (!classes) return text;
        const style = classes.split(" ").reduce<CSSProperties>((acc, name) =>
          Object.prototype.hasOwnProperty.call(theme, name) ? Object.assign(acc, theme[name]) : acc, {});
        return <span key={index} className={`token ${classes}`} style={style}>{text}</span>;
      }) : content}
    </ThemedCodeTag>
  </div>;
});

export const SyntaxHighlightedCode = memo(function SyntaxHighlightedCode({
  language,
  content,
  theme,
  showLineNumbers = false,
}: {
  language: string;
  content: string;
  theme?: CodeTheme;
  showLineNumbers?: boolean;
}) {
  const activeStyle = useActiveCodeStyle(theme);
  return (
    <SyntaxHighlighter
      className={styles.root}
      style={activeStyle}
      language={LANGUAGE_ALIASES[language] ?? (language || "text")}
      PreTag="div"
      CodeTag={ThemedCodeTag}
      showLineNumbers={showLineNumbers}
      wrapLongLines={false}
      lineNumberStyle={{ color: "var(--theme-text-secondary)", minWidth: "3.5em", paddingRight: "1.5em" }}
      customStyle={{ margin: 0, padding: 0, background: "transparent", fontFamily: "var(--code-font, monospace)" }}
    >
      {content}
    </SyntaxHighlighter>
  );
});
