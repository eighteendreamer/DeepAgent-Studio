import { useEffect, useMemo, useState } from "react";
import { Button } from "../shadcn/button";
import { cachedDiff, loadChangeDiff } from "./changeQueries";
import { foldChangeContext, parseChangeDiff, type ChangeDiffLine } from "./changeDiff";
import type { WorkspaceChangeDiff } from "../../types";

export function ChangeDiffView({ cacheKey, load, wrap }: {
  cacheKey: string; load: () => Promise<WorkspaceChangeDiff>; wrap: boolean;
}) {
  const [result, setResult] = useState(() => cachedDiff(cacheKey));
  const [error, setError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const [expanded, setExpanded] = useState<Set<number>>(() => new Set());
  const [limit, setLimit] = useState(250);
  useEffect(() => {
    let cancelled = false;
    setResult(cachedDiff(cacheKey)); setError(null); setExpanded(new Set()); setLimit(250);
    void loadChangeDiff(cacheKey, load).then(data => { if (!cancelled) setResult(data); })
      .catch(err => { if (!cancelled) setError(String(err)); });
    return () => { cancelled = true; };
  }, [cacheKey, load, retry]);
  const rows = useMemo(() => foldChangeContext(parseChangeDiff(result?.text ?? "")), [result]);
  if (error) return <div className="px-4 py-3 text-xs text-red-600" role="alert">{error}
    <Button variant="ghost" size="sm" onClick={() => setRetry(v => v + 1)}>重试</Button></div>;
  if (!result) return <div className="px-4 py-3 text-xs text-text-secondary" role="status">正在读取差异…</div>;
  if (result.unavailable_reason) return <div className="px-4 py-4 text-xs text-text-secondary">{result.unavailable_reason}</div>;
  const line = (row: ChangeDiffLine, key: string | number) => {
    if (row.kind === "hunk") {
      return row.omittedLines
        ? <div key={key} className="change-diff-line change-diff-hunk">{row.omittedLines} 行未修改</div>
        : null;
    }
    return <div key={key} className={`change-diff-line change-diff-${row.kind}`}>
      {row.kind === "meta" ? <span className="change-diff-hunk">{row.text}</span> : <>
        <span className="change-line-number">{row.oldLine}</span><span className="change-line-number">{row.newLine}</span>
        <span className="change-line-sign">{row.kind === "add" ? "+" : row.kind === "remove" ? "−" : " "}</span>
        <code>{row.text || " "}</code>
      </>}
    </div>;
  };
  return <>
    <div className={`change-diff-scroll ${wrap ? "change-diff-wrap" : ""}`} tabIndex={0} role="region" aria-label="代码差异">
      <div className="change-diff-content">{rows.slice(0, limit).map((row, index) => row.kind === "fold" ? <div key={`fold:${row.key}`}>
        <Button variant="ghost" className="change-context-toggle" onClick={() => setExpanded(old => {
          const next = new Set(old); next.has(row.key) ? next.delete(row.key) : next.add(row.key); return next;
        })} aria-expanded={expanded.has(row.key)}>{expanded.has(row.key) ? "收起上下文" : `${row.rows.length} 行未修改 · 展开`}</Button>
        {expanded.has(row.key) && row.rows.map((r, i) => line(r, `${index}:${i}`))}
      </div> : line(row, index))}</div>
    </div>
    {!rows.length && <div className="px-4 py-4 text-xs text-text-secondary">{result.text || "没有可显示的文本差异"}</div>}
    {rows.length > limit && <Button variant="ghost" size="sm" className="w-full" onClick={() => setLimit(v => v + 250)}>继续显示差异</Button>}
    {result.truncated && <div className="px-4 py-2 text-xs text-amber-700">差异较大，已截断显示</div>}
  </>;
}
