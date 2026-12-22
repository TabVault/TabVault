// Timeline: browse snapshots by date and preview exactly what existed then.
//
// Filters are server-side (date range + browser) and recovery points can be
// isolated in the list. Previewed tabs can be opened directly in the browser
// without restoring the whole snapshot.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { api, type BrowserSnapshot, type RestoreMode, type SnapshotRow } from '../api';
import { Favicon, fmtDateTime, groupColor } from './Shared';
import { notifyRestoreResult } from './restoreFeedback';
import SnapshotCompare from './SnapshotCompare';

type Range = 'all' | '24h' | '7d' | '30d';

const RANGE_LABEL: Record<Range, string> = {
  all: 'All time',
  '24h': 'Last 24 h',
  '7d': 'Last 7 days',
  '30d': 'Last 30 days',
};

function rangeToFrom(range: Range): number | undefined {
  const now = Date.now();
  switch (range) {
    case '24h': return now - 86_400_000;
    case '7d': return now - 7 * 86_400_000;
    case '30d': return now - 30 * 86_400_000;
    default: return undefined;
  }
}

export default function Timeline({ notify }: { notify: (msg: string) => void }) {
  const [snapshots, setSnapshots] = useState<SnapshotRow[]>([]);
  const [selected, setSelected] = useState<SnapshotRow | null>(null);
  const [detail, setDetail] = useState<BrowserSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [restoring, setRestoring] = useState(false);
  const [restoringWindow, setRestoringWindow] = useState<string | null>(null);
  const [skipOpen, setSkipOpen] = useState(true);
  const [browser, setBrowser] = useState<string | undefined>(undefined);
  const [range, setRange] = useState<Range>('all');
  const [recoveryOnly, setRecoveryOnly] = useState(false);
  const [limit, setLimit] = useState(1000);
  const [compareOpen, setCompareOpen] = useState(false);
  const closeCompare = useCallback(() => setCompareOpen(false), []);

  const parentRef = useRef<HTMLDivElement>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await api.timeline(rangeToFrom(range), undefined, browser, limit, 0);
      setSnapshots(rows);
      setSelected((cur) => rows.find((r) => r.id === cur?.id) ?? rows[0] ?? null);
    } catch (e) {
      notify(`Could not load timeline: ${String(e)}`);
      setSnapshots([]);
      setSelected(null);
    } finally {
      setLoading(false);
    }
  }, [range, browser, notify, limit]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!selected) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    void api.snapshotDetail(selected.id)
      .then((d) => {
        if (!cancelled) setDetail(d);
      })
      .catch(() => {
        if (!cancelled) setDetail(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selected]);

  const visible = useMemo(
    () => (recoveryOnly ? snapshots.filter((s) => s.recoveryPoint) : snapshots),
    [snapshots, recoveryOnly],
  );

  // If a filter hides the previewed snapshot, move the preview to the first
  // visible one instead of leaving stale detail on screen.
  useEffect(() => {
    if (selected && !visible.some((s) => s.id === selected.id)) {
      setSelected(visible[0] ?? null);
    }
  }, [visible, selected]);

  const virtualizer = useVirtualizer({
    count: visible.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 54,
    overscan: 12,
  });

  const restoreMode = (): RestoreMode => ({ newWindow: true, skipOpen });

  const restoreAll = () => {
    if (!selected) return;
    setRestoring(true);
    void notifyRestoreResult(notify, api.restoreSnapshot(selected.id, restoreMode())).finally(() =>
      setRestoring(false),
    );
  };

  const restoreWindow = (windowId: string, tabCount: number) => {
    if (!selected || restoringWindow !== null) return;
    setRestoringWindow(windowId);
    void notifyRestoreResult(
      notify,
      api.restoreSnapshotWindow(selected.id, windowId, restoreMode()),
      tabCount,
    ).finally(() => setRestoringWindow(null));
  };

  const reasonLabel = (row: SnapshotRow) => {
    switch (row.reason) {
      case 'mass_close': return 'RECOVERY POINT';
      case 'tab_closed': return 'tab closed';
      case 'startup': return 'browser start';
      case 'manual': return 'manual';
      case 'imported': return 'imported';
      default: return row.reason;
    }
  };

  return (
    <div className="screen">
      <div className="screen-header" style={{ justifyContent: 'space-between' }}>
        <div>
          <h1>Timeline</h1>
          <div className="screen-sub">
            {visible.length.toLocaleString()} of {snapshots.length.toLocaleString()} snapshots shown — every point in time is restorable
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', justifyContent: 'flex-end', alignItems: 'center' }}>
          <label className="chip" title="Skip URLs that are already open">
            <input type="checkbox" checked={skipOpen} onChange={(e) => setSkipOpen(e.target.checked)} style={{ marginRight: 6 }} />
            skip already-open
          </label>
          <button className="btn primary" disabled={!selected || restoring} onClick={() => void restoreAll()}>
            {restoring ? 'Restoring…' : 'Restore this snapshot'}
          </button>
        </div>
      </div>

      <div className="screen-header" style={{ marginTop: -4 }}>
        {(['all', '24h', '7d', '30d'] as Range[]).map((r) => (
          <button key={r} className={`chip ${range === r ? 'active' : ''}`} onClick={() => setRange(r)}>
            {RANGE_LABEL[r]}
          </button>
        ))}
        <button
          className={`chip ${recoveryOnly ? 'active' : ''}`}
          aria-pressed={recoveryOnly}
          title="Show only mass-close recovery points"
          onClick={() => setRecoveryOnly((v) => !v)}
        >
          Recovery points only
        </button>
        <select value={browser ?? ''} onChange={(e) => setBrowser(e.target.value || undefined)} aria-label="Browser">
          <option value="">All browsers</option>
          <option value="chrome">Chrome</option>
          <option value="edge">Edge</option>
          <option value="firefox">Firefox</option>
          <option value="brave">Brave</option>
          <option value="opera">Opera</option>
        </select>
        <button className="btn small" onClick={() => void load()}>Refresh</button>
        <button
          className="btn small"
          disabled={snapshots.length < 2}
          title={snapshots.length < 2 ? 'Take at least two snapshots to compare' : 'Pick two snapshots and compare their tabs'}
          onClick={() => setCompareOpen(true)}
        >
          Compare snapshots…
        </button>
        {snapshots.length >= limit && limit < 10_000 && (
          <button
            className="btn small"
            title="Load the next 1,000 snapshots"
            onClick={() => setLimit((n) => Math.min(10_000, n + 1000))}
          >
            Load 1,000 more
          </button>
        )}
      </div>

      <div className="timeline-layout">
        <div
          className="timeline-list"
          ref={parentRef}
          role="listbox"
          aria-label="Snapshots"
          aria-orientation="vertical"
          tabIndex={0}
          onKeyDown={(e) => {
            if (visible.length === 0) return;
            const idx = selected ? Math.max(0, visible.findIndex((s) => s.id === selected.id)) : 0;
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault();
              const step = e.key === 'ArrowDown' ? 1 : -1;
              const next = Math.min(visible.length - 1, Math.max(0, idx + step));
              virtualizer.scrollToIndex(next, { align: 'auto' });
              setSelected(visible[next]);
            } else if (e.key === 'Home') {
              e.preventDefault();
              virtualizer.scrollToIndex(0, { align: 'start' });
              setSelected(visible[0]);
            } else if (e.key === 'End') {
              e.preventDefault();
              virtualizer.scrollToIndex(visible.length - 1, { align: 'end' });
              setSelected(visible[visible.length - 1]);
            } else if (e.key === 'Enter') {
              e.preventDefault();
              void restoreAll();
            }
          }}
        >
          {visible.length === 0 && !loading ? (
            <div className="empty">
              <h3>No snapshots here</h3>
              <p>{snapshots.length > 0 && recoveryOnly ? 'No recovery points in this range — turn off the filter to see all snapshots.' : 'Snapshots arrive as you browse — every minute and every close — fully offline.'}</p>
            </div>
          ) : (
            <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
              {virtualizer.getVirtualItems().map((vi) => {
                const row = visible[vi.index];
                return (
                  <button
                    key={row.id}
                    role="listitem"
                    aria-selected={selected?.id === row.id}
                    className={`snap-row ${selected?.id === row.id ? 'selected' : ''}`}
                    style={{ position: 'absolute', top: 0, left: 0, right: 0, transform: `translateY(${vi.start}px)` }}
                    onClick={() => setSelected(row)}
                  >
                    <span className="snap-time">{fmtDateTime(row.takenMs)}</span>
                    <span className="snap-meta">
                      {row.recoveryPoint && <span className="badge" style={{ color: '#f5c56b', borderColor: '#f5c56b' }}>recovery point</span>}
                      {' '}{row.tabCount} tab{row.tabCount === 1 ? '' : 's'} · {row.windowCount} win
                      <br />{reasonLabel(row)}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="timeline-detail card" aria-label="Snapshot detail">
          {!detail ? (
            <div className="muted" style={{ padding: 20 }}>{loading ? 'Loading…' : 'Select a snapshot on the left to preview it.'}</div>
          ) : (
            <>
              <div className="screen-sub" style={{ marginBottom: 12 }}>
                {fmtDateTime(selected?.takenMs)} · {detail.browser} · {detail.windows.length} window{detail.windows.length === 1 ? '' : 's'} · {detail.windows.flatMap((w) => w.tabs).length} tabs
              </div>
              {detail.windows.map((window) => (
                <div key={window.windowId} style={{ marginBottom: 18 }}>
                  <div className="group-banner" style={{ borderRadius: 8, marginBottom: 6 }}>
                    Window #{window.windowId}{window.focused ? ' · focused' : ''}{window.incognito ? ' · incognito' : ''}
                    <span style={{ marginLeft: 'auto' }}>{window.tabs.length} tabs</span>
                    <button
                      className="btn small"
                      disabled={restoringWindow !== null || window.tabs.length === 0}
                      title="Reopen only this window's tabs, pins and groups in a new browser window"
                      onClick={() => restoreWindow(window.windowId, window.tabs.length)}
                    >
                      {restoringWindow === window.windowId ? 'Restoring…' : 'Restore window'}
                    </button>
                  </div>
                  {window.tabs.map((tab, i) => (
                    <div key={`${window.windowId}-${i}`} className="row" style={{ minHeight: 42, padding: '6px 12px' }}>
                      <Favicon url={tab.url} title={tab.title} />
                      <div className="row-text" style={{ flex: 1 }}>
                        <div className="row-title" title={tab.url}>{tab.title || tab.url}</div>
                        <div className="row-meta">
                          <span className="domain">{tab.groupName ? <span style={{ color: groupColor(tab.groupColor) }}>● {tab.groupName} · </span> : null}{(() => { try { return new URL(tab.url).hostname; } catch { return tab.url; } })()}</span>
                          {tab.pinned && <span className="badge pin">pinned</span>}
                        </div>
                      </div>
                      <button
                        className="btn small"
                        title="Open this URL in your default browser"
                        onClick={() =>
                          void api.openUrl(tab.url)
                            .then(() => notify('Opened in your browser.'))
                            .catch((e) => notify(`Could not open URL: ${String(e)}`))
                        }
                      >
                        Open
                      </button>
                    </div>
                  ))}
                </div>
              ))}
            </>
          )}
        </div>
      </div>

      <SnapshotCompare
        open={compareOpen}
        snapshots={snapshots}
        notify={notify}
        onClose={closeCompare}
      />
    </div>
  );
}
