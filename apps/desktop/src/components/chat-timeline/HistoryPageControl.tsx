import { Button } from "../shadcn/button";

export function HistoryPageControl({ available, loading, error, onLoad, onReload, onReadFull }: {
  available: boolean; loading: boolean; error?: string | null; onLoad?: () => void; onReload?: () => void; onReadFull?: () => void;
}) {
  if (!available && !loading && !error) return null;
  return <div className="chat-content-width mx-auto mb-5 flex w-full flex-col items-center gap-2" data-history-pages>
    <Button variant="ghost" size="sm" onClick={onLoad} disabled={loading}>
      {loading ? "正在加载…" : error ? "重试加载更早的对话" : "加载更早的对话"}
    </Button>
    {error && <div className="flex items-center gap-2">
      {onReload && <Button variant="ghost" size="sm" onClick={onReload}>重新加载最近对话</Button>}
      {onReadFull && <Button variant="ghost" size="sm" onClick={onReadFull}>读取完整历史</Button>}
    </div>}
    {error && <span role="status" className="text-xs text-text-secondary">{error}</span>}
  </div>;
}
