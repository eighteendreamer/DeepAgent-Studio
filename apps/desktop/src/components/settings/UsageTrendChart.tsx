import { memo, useMemo } from "react";
import { LineChart } from "../arc/line-chart/line-chart";
import { formatTokens } from "../chat-timeline/format";
import type { UsagePoint } from "./usageStatistics";

interface Props {
  points: readonly UsagePoint[];
  locale: string;
  labels: { total: string; summary: string; error: string };
}

/** Arc line chart for the usage trend. One series, no legend, no second comparison line. */
export const UsageTrendChart = memo(function UsageTrendChart({ points, locale, labels }: Props) {
  const data = useMemo(() => {
    const day = new Intl.DateTimeFormat(locale, { month: "short", day: "numeric", timeZone: "UTC" });
    const month = new Intl.DateTimeFormat(locale, { month: "short", timeZone: "UTC" });
    const full = new Intl.DateTimeFormat(locale, {
      year: "numeric", month: "short", day: "numeric", weekday: "short", timeZone: "UTC",
    });
    return points.map(point => {
      const monthly = point.date.length === 7;
      const parsed = Date.parse(monthly ? `${point.date}-01T00:00:00Z` : `${point.date}T00:00:00Z`);
      return {
        key: point.date,
        label: full.format(parsed),
        axisLabel: (monthly ? month : day).format(parsed),
        values: { total: Number.isFinite(point.total) ? point.total : 0 },
      };
    });
  }, [points, locale]);
  const series = useMemo(() => [{
    key: "total",
    label: labels.total,
    area: true,
    color: "var(--theme-fg)",
  }], [labels.total]);
  return <LineChart
    className="usage-trend-chart"
    label={labels.summary}
    categoryLabel={locale.startsWith("zh") ? "日期" : "Date"}
    data={data}
    series={series}
    height={188}
    legend={false}
    formatValue={value => formatTokens(value)}
    formatTick={formatTokens}
    unit="Token"
    curve="linear"
  />;
});
