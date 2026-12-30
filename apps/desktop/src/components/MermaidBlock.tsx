import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

let runtime: Promise<typeof import("mermaid")["default"]> | undefined;
let renderSequence = 0;

function loadMermaid() {
  runtime ??= import("mermaid").then(({ default: mermaid }) => {
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      suppressErrorRendering: true,
      maxTextSize: 50_000,
      maxEdges: 500,
      // Model-provided directives must not relax the host's rendering policy.
      secure: ["secure", "securityLevel", "startOnLoad", "suppressErrorRendering", "maxTextSize", "maxEdges"],
    });
    return mermaid;
  });
  return runtime;
}

export function MermaidBlock({ content }: { content: string }) {
  const { t } = useTranslation();
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [result, setResult] = useState<{ source: string; svg?: string; error?: string } | null>(null);

  useEffect(() => {
    let cancelled = false;
    // Coalesce token updates; incomplete diagrams remain readable as source.
    const timer = setTimeout(() => {
      void (async () => {
        let staging: HTMLDivElement | undefined;
        try {
          const mermaid = await loadMermaid();
          if (cancelled) return;
          staging = document.createElement("div");
          staging.setAttribute("aria-hidden", "true");
          Object.assign(staging.style, { position: "absolute", left: "-10000px", visibility: "hidden" });
          document.body.appendChild(staging);
          const { svg } = await mermaid.render(`mermaid-${id}-${++renderSequence}`, content, staging);
          if (!cancelled) setResult({ source: content, svg });
        } catch (error) {
          if (!cancelled) setResult({ source: content, error: error instanceof Error ? error.message : String(error) });
        } finally {
          staging?.remove();
        }
      })();
    }, 120);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [content, id]);

  const current = result?.source === content ? result : null;
  return (
    <div className="my-3 max-w-full overflow-x-auto rounded-lg border border-border-theme bg-white p-3 text-slate-900">
      {current?.svg ? (
        // Mermaid's strict mode sanitizes SVG and disables diagram click handlers.
        <div role="img" aria-label={t("markdown.mermaidDiagram")} className="[&_svg]:h-auto [&_svg]:max-w-full"
          dangerouslySetInnerHTML={{ __html: current.svg }} />
      ) : (
        <div>
          <p role="status" className="mb-2 text-xs text-slate-600">{current?.error ? t("markdown.mermaidError") : t("markdown.mermaidLoading")}</p>
          <pre className="m-0 overflow-x-auto whitespace-pre bg-transparent p-0 text-xs"><code>{content}</code></pre>
        </div>
      )}
    </div>
  );
}
