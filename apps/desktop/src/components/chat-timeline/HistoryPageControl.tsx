import { Button } from "../shadcn/button";
import { useTranslation } from "react-i18next";

export function HistoryPageControl({ available, loading, error, onLoad, onReload, onReadFull }: {
  available: boolean; loading: boolean; error?: string | null; onLoad?: () => void; onReload?: () => void; onReadFull?: () => void;
}) {
  const { t } = useTranslation();
  if (!available && !loading && !error) return null;
  return <div className="mx-auto mb-5 flex max-w-4xl flex-col items-center gap-2" data-history-pages>
    <Button variant="ghost" size="sm" onClick={onLoad} disabled={loading}>
      {loading ? t("chatTimeline.loadingHistory") : error ? t("chatTimeline.retryOlder") : t("chatTimeline.loadOlder")}
    </Button>
    {error && <div className="flex items-center gap-2">
      {onReload && <Button variant="ghost" size="sm" onClick={onReload}>{t("chatTimeline.reloadRecent")}</Button>}
      {onReadFull && <Button variant="ghost" size="sm" onClick={onReadFull}>{t("chatTimeline.readFullHistory")}</Button>}
    </div>}
    {error && <span role="status" className="text-xs text-text-secondary">{error}</span>}
  </div>;
}
