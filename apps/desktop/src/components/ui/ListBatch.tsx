import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";

const BATCH = 30;

export function useListBatch<T>(items: T[], filter = "") {
  const [page, setPage] = useState({ filter, limit: BATCH });
  if (filter !== page.filter) setPage({ filter, limit: BATCH });
  return {
    rows: useMemo(() => items.slice(0, page.limit), [items, page.limit]),
    more: page.limit < items.length
      ? <LoadMore onClick={() => setPage(previous => ({ filter, limit: previous.limit + BATCH }))} />
      : null,
  };
}

export function LoadMore({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
  const { t } = useTranslation();
  return <Button className="mx-auto my-2 flex" variant="ghost" disabled={disabled} onClick={onClick}>
    {t("listMore")}
  </Button>;
}
