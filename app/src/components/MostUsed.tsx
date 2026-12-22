// Most Used: your top sites by visits and active time, across windows.

import { useCallback, useEffect, useMemo, useState } from 'react';
import { api, type DayActivity, type SiteStatRow } from '../api';
import { Favicon, fmtMs, loadStored, storeValue } from './Shared';
import ActivityChart from './ActivityChart';

type Window = 'day' | 'week' | 'month' | 'all';
type Metric = 'count' | 'active';

const WINDOWS: { key: Window; label: string }[] = [
  { key: 'day', label: 'Today' },
  { key: 'week', label: 'This week' },
  { key: 'month', label: 'This month' },
  { key: 'all', label: 'All time' },
];

const KNOWN_BROWSERS = ['chrome', 'edge', 'firefox', 'brave', 'opera'];
const VIEW_KEY = 'tabvault.mostused.view';

function loadMostUsedView(): { window: Window; metric: Metric; browser: string } {
  const raw = loadStored<Record<string, unknown>>(VIEW_KEY, {});
  return {
    window: typeof raw.window === 'string' && ['day', 'week', 'month', 'all'].includes(raw.window)
      ? (raw.window as Window)
      : 'week',
    metric: raw.metric === 'active' ? 'active' : 'count',
    browser: typeof raw.browser === 'string' ? raw.browser : '',
  };
}

export default function MostUsed({ notify }: { notify: (msg: string) => void }) {
  const [initialView] = useState(loadMostUsedView);
  const [sites, setSites] = useState<SiteStatRow[]>([]);
  const [window, setWindow] = useState<Window>(initialView.window);
  const [metric, setMetric] = useState<Metric>(initialView.metric);
  const [loading, setLoading] = useState(true);
  const [activity, setActivity] = useState<DayActivity[]>([]);
  const [activityLoading, setActivityLoading] = useState(true);
  const [browser, setBrowser] = useState<string | undefined>(initialView.browser || undefined);
  const [browsers, setBrowsers] = useState<string[]>([]);
  const browserOptions = useMemo(
    () => [...new Set([...KNOWN_BROWSERS, ...browsers])],
    [browsers],
  );

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setSites(await api.topSites(window, metric, 40, browser));
    } catch (e) {
      notify(`Could not load statistics: ${String(e)}`);
      setSites([]);
    } finally {
      setLoading(false);
    }
  }, [window, metric, browser, notify]);

  const loadActivity = useCallback(async () => {
    setActivityLoading(true);
    try {
      setActivity(await api.activityByDay(30, browser));
    } catch (e) {
      notify(`Could not load the activity chart: ${String(e)}`);
      setActivity([]);
    } finally {
      setActivityLoading(false);
    }
  }, [browser, notify]);

  const loadBrowsers = useCallback(async () => {
    try {
      setBrowsers(await api.statBrowsers());
    } catch {
      setBrowsers([]);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    void loadActivity();
  }, [loadActivity]);

  useEffect(() => {
    void loadBrowsers();
  }, [loadBrowsers]);

  useEffect(() => {
    storeValue(VIEW_KEY, { window, metric, browser: browser ?? '' });
  }, [window, metric, browser]);

  const hasCustomView = window !== 'week' || metric !== 'count' || browser !== undefined;

  const resetView = () => {
    setWindow('week');
    setMetric('count');
    setBrowser(undefined);
  };

  const max = useMemo(
    () => sites.reduce((acc, s) => Math.max(acc, metric === 'count' ? s.visitCount : s.activeMs), 1),
    [sites, metric],
  );

  return (
    <div className="screen">
      <div className="screen-header" style={{ justifyContent: 'space-between' }}>
        <div>
          <h1>Most Used</h1>
          <div className="screen-sub">top sites for the selected period — visits come from daily rollups; active time is counted when a tab closes</div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', justifyContent: 'flex-end', alignItems: 'center' }}>
          {WINDOWS.map((w) => (
            <button key={w.key} className={`chip ${window === w.key ? 'active' : ''}`} onClick={() => setWindow(w.key)}>
              {w.label}
            </button>
          ))}
          <div style={{ width: 1 }} />
          <button className={`chip ${metric === 'count' ? 'active' : ''}`} onClick={() => setMetric('count')}>Visits</button>
          <button className={`chip ${metric === 'active' ? 'active' : ''}`} onClick={() => setMetric('active')}>Active time</button>
          <select
            value={browser ?? ''}
            onChange={(e) => setBrowser(e.target.value || undefined)}
            aria-label="Statistics browser"
          >
            <option value="">All browsers</option>
            {browserOptions.map((b) => (
              <option key={b} value={b}>{b.charAt(0).toUpperCase() + b.slice(1)}</option>
            ))}
          </select>
          {hasCustomView && (
            <button
              className="btn small"
              title="Reset period, metric and browser for Most Used"
              onClick={resetView}
            >
              Reset view
            </button>
          )}
        </div>
      </div>

      <ActivityChart
        data={activity}
        metric={metric}
        onMetricChange={setMetric}
        loading={activityLoading}
        browsers={browserOptions}
        browser={browser}
        onBrowserChange={setBrowser}
      />

      {sites.length === 0 && !loading ? (
        <div className="empty">
          <h3>{browser ? `No statistics for ${browser.charAt(0).toUpperCase() + browser.slice(1)} yet` : 'No statistics yet'}</h3>
          <p>{browser ? 'Try All browsers or another period, or use your browser and the numbers fill in.' : 'Use your browser and the numbers fill in. You can also seed them from your browser\'s history via “Recover from the past”.'}</p>
        </div>
      ) : (
        <div className="list" style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 8, overflow: 'auto' }}>
          {sites.map((site, i) => {
            const value = metric === 'count' ? site.visitCount : site.activeMs;
            return (
              <div key={site.id} className="site-card">
                <span className="muted" style={{ width: 26, textAlign: 'right', fontVariantNumeric: 'tabular-nums' }}>{i + 1}</span>
                <Favicon url={site.url} title={site.title} />
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="row-title" title={site.url}>{site.title || site.domain}</div>
                  <div className="row-meta">
                    <span className="domain">{site.domain}</span>
                    {site.pinned && <span className="badge pin">pinned</span>}
                  </div>
                  <div className="bar" aria-hidden>
                    <div style={{ width: `${(value / max) * 100}%` }} />
                  </div>
                </div>
                <div style={{ textAlign: 'right', minWidth: 92 }}>
                  <div style={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                    {metric === 'count' ? site.visitCount.toLocaleString() : fmtMs(site.activeMs)}
                  </div>
                  <div className="muted" style={{ fontSize: 11 }}>{metric === 'count' ? 'visits' : 'active'}</div>
                </div>
                <button
                  className="btn small"
                  title="Open this URL in your default browser"
                  onClick={() =>
                    void api.openUrl(site.url)
                      .then(() => notify('Opened in your browser.'))
                      .catch((e) => notify(`Could not open URL: ${String(e)}`))
                  }
                >
                  Open
                </button>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
