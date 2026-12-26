import { createRoot, type Root } from 'react-dom/client';
import { motion } from 'motion/react';
import { useState } from 'react';
import { BarChart, type BarChartDatum } from './bar-chart/bar-chart';
import { UserMenu, type ThemeChoice, type UserMenuStatus } from './user-menu/user-menu';
import './tokens.css';

type HistoryEntry = { date: string; end_points: number; earned: number };

const DAY_NAMES = ['CN', 'T2', 'T3', 'T4', 'T5', 'T6', 'T7'];

function buildDays(history: HistoryEntry[], rangeDays: 7 | 30): { data: BarChartDatum[]; period: string } {
  const byDate = new Map(history.map((h) => [h.date, h.earned || 0]));
  const now = new Date();
  const data: BarChartDatum[] = [];
  for (let i = rangeDays - 1; i >= 0; i--) {
    const d = new Date(now);
    d.setDate(now.getDate() - i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    const short = `${String(d.getDate()).padStart(2, '0')}/${String(d.getMonth() + 1).padStart(2, '0')}`;
    data.push({
      key: iso,
      label: `${DAY_NAMES[d.getDay()]}, ${short}`,
      axisLabel: short,
      value: byDate.get(iso) || 0,
    });
  }
  const period = data.length ? `${data[0]!.axisLabel} – ${data[data.length - 1]!.axisLabel}` : '';
  return { data, period };
}

function computeRangeDelta(history: HistoryEntry[], rangeDays: 7 | 30): { text: string; tone: 'up' | 'down' | 'flat'; note: string } {
  const byDate = new Map(history.map((h) => [h.date, h.earned || 0]));
  const now = new Date();
  let curr = 0;
  let prev = 0;
  for (let i = 0; i < rangeDays; i++) {
    const dc = new Date(now);
    dc.setDate(now.getDate() - i);
    const isoC = `${dc.getFullYear()}-${String(dc.getMonth() + 1).padStart(2, '0')}-${String(dc.getDate()).padStart(2, '0')}`;
    curr += byDate.get(isoC) || 0;

    const dp = new Date(now);
    dp.setDate(now.getDate() - (rangeDays + i));
    const isoP = `${dp.getFullYear()}-${String(dp.getMonth() + 1).padStart(2, '0')}-${String(dp.getDate()).padStart(2, '0')}`;
    prev += byDate.get(isoP) || 0;
  }
  if (prev <= 0) return { text: '--', tone: 'flat', note: 'Chưa có dữ liệu kỳ trước' };
  const pct = ((curr - prev) / prev) * 100;
  const note = `So với ${rangeDays} ngày trước`;
  if (pct > 0) return { text: `+${pct.toFixed(1)}%`, tone: 'up', note };
  if (pct < 0) return { text: `${pct.toFixed(1)}%`, tone: 'down', note };
  return { text: '0.0%', tone: 'flat', note };
}

function StatsArcChart({ history }: { history: HistoryEntry[] }) {
  const [range, setRange] = useState<7 | 30>(7);
  const { data, period } = buildDays(history, range);
  const delta = computeRangeDelta(history, range);

  return (
    <div className="arc-card">
      <div className="arc-top-right">
        <div className="arc-top-controls">
          <span className={`arc-delta arc-delta--${delta.tone}`} title={delta.note}>
            {delta.text}
          </span>
          <div className="arc-toggle-bar" role="group" aria-label="Khoảng thời gian biểu đồ">
            {([7, 30] as const).map((r) => (
              <button
                key={r}
                type="button"
                className="arc-toggle-btn"
                data-active={range === r}
                aria-pressed={range === r}
                onClick={() => setRange(r)}
              >
                {range === r && (
                  <motion.span
                    layoutId="arcRangePill"
                    className="arc-toggle-pill"
                    transition={{ type: 'spring', visualDuration: 0.2, bounce: 0 }}
                  />
                )}
                {r} ngày
              </button>
            ))}
          </div>
        </div>
        <span className="arc-delta-note">{delta.note}</span>
      </div>
      <BarChart
        data={data}
        label="Xu kiếm được"
        period={period}
        unit="xu"
        averageLabel={`Trung bình ${range} ngày`}
        valueLabel="Kiếm được"
        categoryLabel="Ngày"
        height={138}
      />
    </div>
  );
}

let chartRoot: Root | null = null;
let chartMountEl: HTMLElement | null = null;
let userMenuRoot: Root | null = null;
let userMenuMountEl: HTMLElement | null = null;

type UserMenuMountProps = {
  name: string;
  subtitle: string;
  status: UserMenuStatus;
  theme: ThemeChoice;
  running: boolean;
  onThemeChange: (theme: ThemeChoice) => void;
  onOpenSettings: () => void;
  onOpenGuide: () => void;
  onLogin: () => void;
};

declare global {
  interface Window {
    renderArcStatsChart?: (el: HTMLElement, history: HistoryEntry[]) => void;
    renderArcUserMenu?: (el: HTMLElement, props: UserMenuMountProps) => void;
  }
}

window.renderArcStatsChart = (el: HTMLElement, history: HistoryEntry[]) => {
  if (!chartRoot || chartMountEl !== el) {
    chartRoot?.unmount();
    chartMountEl = el;
    chartRoot = createRoot(el);
  }
  chartRoot.render(<StatsArcChart history={history} />);
};

window.renderArcUserMenu = (el: HTMLElement, props: UserMenuMountProps) => {
  if (!userMenuRoot || userMenuMountEl !== el) {
    userMenuRoot?.unmount();
    userMenuMountEl = el;
    userMenuRoot = createRoot(el);
  }
  userMenuRoot.render(<UserMenu {...props} />);
};
