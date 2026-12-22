// Compact 30-day activity chart built from the daily visit rollups.
// Bars are keyboard-focusable and show a hover/focus readout; the switch
// changes between visits and active time for both the chart and the list.

import { useState } from 'react';
import type { DayActivity } from '../api';
import { fmtMs } from './Shared';

type Metric = 'count' | 'active';

function dayLabel(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function valueOf(day: DayActivity, metric: Metric): number {
  return metric === 'count' ? day.visitCount : day.activeMs;
}

function valueText(day: DayActivity, metric: Metric): string {
  return metric === 'count'
    ? `${day.visitCount.toLocaleString()} visit${day.visitCount === 1 ? '' : 's'}`
    : `${fmtMs(day.activeMs)} active`;
}

export default function ActivityChart({
  data,
  metric,
  onMetricChange,
  loading,
  browsers,
  browser,
  onBrowserChange,
}: {
  data: DayActivity[];
  metric: Metric;
  onMetricChange: (metric: Metric) => void;
  loading?: boolean;
  browsers: string[];
  browser?: string;
  onBrowserChange: (browser: string | undefined) => void;
}) {
  const [hovered, setHovered] = useState<number | null>(null);
  const max = Math.max(1, ...data.map((d) => valueOf(d, metric)));
  const total = data.reduce((sum, d) => sum + valueOf(d, metric), 0);
  const active = hovered !== null ? data[hovered] : null;

  return (
    <div className="card activity-card">
      <div className="activity-head">
        <div>
          <div className="activity-title">Last 30 days</div>
          <div className="muted" style={{ fontSize: 11.5 }}>
            {metric === 'count' ? 'Visits per day' : 'Active time per day'}
            {browser ? ` · ${browser.charAt(0).toUpperCase() + browser.slice(1)}` : ''} · from daily visit rollups
          </div>
        </div>
        <div className="activity-toggle" role="group" aria-label="Activity chart metric">
          <button
            className={`chip ${metric === 'count' ? 'active' : ''}`}
            aria-pressed={metric === 'count'}
            onClick={() => onMetricChange('count')}
          >
            Visits
          </button>
          <button
            className={`chip ${metric === 'active' ? 'active' : ''}`}
            aria-pressed={metric === 'active'}
            onClick={() => onMetricChange('active')}
          >
            Active time
          </button>
        </div>
        <select
          value={browser ?? ''}
          onChange={(e) => onBrowserChange(e.target.value || undefined)}
          aria-label="Activity chart browser"
          style={{ minWidth: 120 }}
        >
          <option value="">All browsers</option>
          {browsers.map((b) => (
            <option key={b} value={b}>{b.charAt(0).toUpperCase() + b.slice(1)}</option>
          ))}
        </select>
        <div className="activity-readout" aria-live="polite">
          {loading
            ? 'Loading…'
            : active
              ? `${dayLabel(active.dayMs)} · ${valueText(active, metric)}`
              : `${metric === 'count' ? `${total.toLocaleString()} visits` : `${fmtMs(total)} active`} total`}
        </div>
      </div>

      {loading && data.length === 0 ? (
        <div className="activity-empty">Loading daily rollups…</div>
      ) : data.length === 0 || total === 0 ? (
        <div className="activity-empty">
          <b>No daily rollups yet.</b> Browse with TabVault recording on, close a tab, or seed
          Most Used from browser history. The last 30 days will fill in here.
        </div>
      ) : (
        <>
          <div
            className="chart-bars"
            role="img"
            aria-label={`${metric === 'count' ? 'Visits' : 'Active time'} per day for the last ${data.length} days${browser ? ` in ${browser}` : ''}`}
          >
            {data.map((day, index) => {
              const value = valueOf(day, metric);
              const pct = value > 0 ? Math.max(4, Math.round((value / max) * 100)) : 0;
              return (
                <button
                  key={day.dayMs}
                  type="button"
                  className={`chart-bar ${hovered === index ? 'active' : ''}`}
                  aria-label={`${dayLabel(day.dayMs)}: ${valueText(day, metric)}`}
                  title={`${dayLabel(day.dayMs)} · ${valueText(day, metric)}`}
                  onMouseEnter={() => setHovered(index)}
                  onMouseLeave={() => setHovered(null)}
                  onFocus={() => setHovered(index)}
                  onBlur={() => setHovered(null)}
                >
                  <span
                    className="chart-bar-fill"
                    style={{ height: `${pct}%`, opacity: hovered === null || hovered === index ? 1 : 0.55 }}
                  />
                </button>
              );
            })}
          </div>
          <div className="chart-axis">
            <span>{dayLabel(data[0].dayMs)}</span>
            <span>{data.length > 1 ? dayLabel(data[data.length - 1].dayMs) : ''}</span>
          </div>
        </>
      )}
    </div>
  );
}
