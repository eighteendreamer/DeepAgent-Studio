import "./prismWorkerSetup";
import Prism from "prismjs";
import "prismjs/components/prism-bash";
import "prismjs/components/prism-c";
import "prismjs/components/prism-cpp";
import "prismjs/components/prism-go";
import "prismjs/components/prism-java";
import "prismjs/components/prism-json";
import "prismjs/components/prism-jsx";
import "prismjs/components/prism-python";
import "prismjs/components/prism-rust";
import "prismjs/components/prism-sql";
import "prismjs/components/prism-typescript";
import "prismjs/components/prism-tsx";
import "prismjs/components/prism-toml";
import "prismjs/components/prism-yaml";
import type { CodeToken } from "./highlightCode";

// Send text and grammar classes only. Never interpret a model's output as HTML.
function tokenize(language: string, content: string) {
  if (!Object.prototype.hasOwnProperty.call(Prism.languages, language)) return null;
  const grammar = Prism.languages[language];
  if (!grammar || typeof grammar !== "object") return null;
  const tokens: CodeToken[] = [];
  function visit(node: Prism.TokenStream, parent = "") {
    if (Array.isArray(node)) {
      for (const child of node) visit(child, parent);
    } else if (typeof node === "string") {
      const last = tokens[tokens.length - 1];
      if (last && last[1] === parent) last[0] += node;
      else tokens.push([node, parent]);
    } else {
      const alias = Array.isArray(node.alias) ? node.alias.join(" ") : node.alias ?? "";
      visit(node.content, `${parent} ${node.type} ${alias}`.trim());
    }
  }
  visit(Prism.tokenize(content, grammar));
  if (tokens.length > 16000 || tokens.map(([text]) => text).join("") !== content) return null;
  return tokens;
}

self.onmessage = ({ data }: MessageEvent<{ language: string; content: string }>) => {
  try {
    self.postMessage(tokenize(data.language, data.content));
  } catch {
    self.postMessage(null);
  }
};
