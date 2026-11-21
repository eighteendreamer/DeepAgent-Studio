import { memo, type ComponentPropsWithoutRef } from "react";
import { PrismLight as SyntaxHighlighter } from "react-syntax-highlighter";
import { vs, vscDarkPlus } from "react-syntax-highlighter/dist/esm/styles/prism";
import { useThemeContext } from "../theme/ThemeProvider";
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
};

Object.entries(LANGUAGES).forEach(([name, grammar]) => {
  SyntaxHighlighter.registerLanguage(name, grammar);
});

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

export const SyntaxHighlightedCode = memo(function SyntaxHighlightedCode({
  language,
  content,
  theme,
}: {
  language: string;
  content: string;
  theme?: CodeTheme;
}) {
  const activeStyle = useActiveCodeStyle(theme);
  return (
    <SyntaxHighlighter
      style={activeStyle}
      language={language || "text"}
      PreTag="div"
      CodeTag={ThemedCodeTag}
      customStyle={{ margin: 0, padding: 0, background: "transparent", fontFamily: "var(--code-font, monospace)" }}
    >
      {content}
    </SyntaxHighlighter>
  );
});
