import { useEffect, useState, useCallback, useRef } from "react";
import { LoaderCircle, Wallet } from "lucide-react";
import { useTranslation } from "react-i18next";

import { getBalance, SETTINGS_CHANGED_EVENT, type SettingsChangedDetail } from "../api";
import { formatBalanceAmount } from "./chat-timeline/format";
import type { Balance, BalanceInfo } from "../types";

/**
 * The selected provider's balance. Click to refresh.
 */
export function BalanceChip() {
  const { t } = useTranslation();
  const [balance, setBalance] = useState<Balance | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const aborted = useRef(false);
  const generation = useRef(0);

  const refresh = useCallback(async () => {
    const requested = ++generation.current;
    setLoading(true);
    setError(null);
    setBalance(null);
    try {
      const next = await getBalance();
      if (!aborted.current && requested === generation.current) setBalance(next);
    } catch (e) {
      if (!aborted.current && requested === generation.current) {
        setBalance(null);
        setError((e as Error).message ?? String(e));
      }
    } finally {
      if (!aborted.current && requested === generation.current) setLoading(false);
    }
  }, []);

  // Load once on mount. After that, only refresh for auth/balance-relevant
  // settings changes; model / thinking-depth changes should not hit
  // DeepSeek's `/user/balance`.
  useEffect(() => {
    aborted.current = false;
    refresh();
    const onChanged = (event: Event) => {
      const detail = (event as CustomEvent<SettingsChangedDetail>).detail;
      if (!detail || detail.affectsBalance || detail.reason === "api_key") refresh();
    };
    window.addEventListener(SETTINGS_CHANGED_EVENT, onChanged);
    return () => {
      aborted.current = true;
      generation.current += 1;
      window.removeEventListener(SETTINGS_CHANGED_EVENT, onChanged);
    };
  }, [refresh]);

  const primary = balance?.infos[0];
  const label = formatLabel(primary, loading, error, t);
  const tone = pickTone(balance, error, loading);

  return (
    <button
      type="button"
      aria-description={error ?? (balance?.is_available === false ? t("balanceChip.depleted") : t("balanceChip.refreshHint"))}
      onClick={(e) => {
        e.stopPropagation();
        if (!loading) refresh();
      }}
      data-balance-trigger=""
      className={`inline-flex items-center text-[12px] font-medium cursor-pointer transition-colors duration-100 ease-out ${tone}`}
    >
      {loading ? (
        <LoaderCircle className="mr-2 h-3 w-3 animate-spin" />
      ) : (
        <Wallet className="mr-2 h-3 w-3" />
      )}
      {label}
    </button>
  );
}

function pickTone(
  balance: Balance | null,
  error: string | null,
  loading: boolean,
): string {
  if (loading) return "text-text-secondary";
  if (error) return "text-text-secondary hover:text-text-base";
  if (balance?.is_available === false) return "text-amber-600 hover:text-amber-700";
  return "text-text-secondary hover:text-text-base";
}

function formatLabel(
  primary: BalanceInfo | undefined,
  loading: boolean,
  error: string | null,
  t: (key: string) => string,
): string {
  if (loading && !primary) return t("balanceChip.loading");
  if (error) return t("balanceChip.unavailable");
  if (!primary) return t("balanceChip.notSet");
  return `${t("balanceChip.label")} ${formatBalanceAmount(primary.currency, primary.total_balance, primary.unlimited)}`;
}
