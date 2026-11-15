import { when } from "@/format";
import type { QualityHistoryItem } from "@/api";

export function QualityTrend({
  history,
  onFail = "fail",
  maxDots = 12,
}: {
  history: QualityHistoryItem[];
  onFail?: string;
  maxDots?: number;
}) {
  if (history.length === 0) {
    return <span className="text-2xs text-muted">—</span>;
  }

  // History comes in newest first; reverse so trend flows left-to-right (oldest -> newest)
  const items = [...history.slice(0, maxDots)].reverse();

  return (
    <div className="flex items-center gap-1" title={`${history.length} check run${history.length === 1 ? "" : "s"} recorded`}>
      {items.map((h, i) => {
        const isFail = !h.passed && onFail === "fail";
        const isWarn = !h.passed && onFail === "warn";
        const statusLabel = h.passed ? "Passed" : isWarn ? "Warning" : "Failed";

        const bgClass = h.passed
          ? "bg-success"
          : isWarn
            ? "bg-warning"
            : "bg-danger";

        return (
          <div
            key={`${h.run_key}-${i}`}
            className={`h-2.5 w-2.5 rounded-full transition-transform hover:scale-125 ${bgClass}`}
            title={`${statusLabel} (${when(h.at_ms)}): value = ${h.value || "0"}`}
            aria-label={`${statusLabel} at ${when(h.at_ms)} with value ${h.value}`}
          />
        );
      })}
    </div>
  );
}
