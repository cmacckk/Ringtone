import type { RingsSnapshot } from "./api";

const RADII = [40, 31, 22] as const;
const COLORS = ["--ring-day", "--ring-week", "--ring-month"] as const;
const WIDTH = 7;

function ratio(done: number, total: number): number {
  return total === 0 ? 0 : Math.min(1, Math.max(0, done / total));
}

/**
 * 顶部的三个圆环（日 / 周 / 月完成度），照手表活动环的意思画。
 *
 * 数字全部来自后端 `progress_rings`（与列表、周条、总览同一套展开逻辑）；
 * 「空日不计分母」也在那边成立，所以这里只管画。
 * `total = 0` 时画空心环、中心显示 `—`：没安排不等于没完成。
 */
export default function ProgressRings({ rings }: { rings: RingsSnapshot | null }) {
  const day = rings?.day ?? { done: 0, total: 0 };
  const week = rings?.week ?? { done: 0, total: 0 };
  const month = rings?.month ?? { done: 0, total: 0 };
  const pairs = [day, week, month];
  const dayPct = ratio(day.done, day.total);

  return (
    <div className="rings">
      <div className="rings-canvas">
        <svg viewBox="0 0 100 100" className="rings-svg" aria-hidden="true">
          {RADII.map((r) => (
            <circle
              key={`track-${r}`}
              cx="50"
              cy="50"
              r={r}
              fill="none"
              stroke="var(--card-2)"
              strokeWidth={WIDTH}
            />
          ))}
          {RADII.map((r, i) => {
            const p = ratio(pairs[i].done, pairs[i].total);
            const c = 2 * Math.PI * r;
            return (
              <circle
                key={`arc-${r}`}
                cx="50"
                cy="50"
                r={r}
                fill="none"
                stroke={`var(${COLORS[i]})`}
                strokeWidth={WIDTH}
                strokeLinecap="round"
                strokeDasharray={c}
                strokeDashoffset={c * (1 - p)}
                transform="rotate(-90 50 50)"
              />
            );
          })}
        </svg>
        <span className="rings-center">
          {day.total === 0 ? "—" : `${Math.round(dayPct * 100)}%`}
        </span>
      </div>
      <div className="rings-legend">
        <span>
          <i style={{ background: "var(--ring-day)" }} />日 {day.done}/{day.total}
        </span>
        <span>
          <i style={{ background: "var(--ring-week)" }} />周 {week.done}/{week.total}
        </span>
        <span>
          <i style={{ background: "var(--ring-month)" }} />月 {month.done}/{month.total}
        </span>
      </div>
    </div>
  );
}
