// Timeline: browse snapshots by date and preview exactly what existed then.
//
// Filters are server-side (date range + browser) and recovery points can be
// isolated in the list. Previewed tabs can be opened directly in the browser
// without restoring the whole snapshot.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { api, type BrowserSnapshot, type RestoreMode, type SnapshotRow, type SnapshotTabHit, type TimelineChange } from '../api';
import { Favicon, fmtDateTime, groupColor, copyToClipboard, loadStored, storeValue } from './Shared';
import { notifyRestoreResult } from './restoreFeedback';
import SnapshotCompare from './SnapshotCompare';
import type { Screen } from './Sidebar';

type Range = 'all' | '24h' | '7d' | '30d';

interface HitSnapshotGroup {
  snapshotId: number;
  takenMs: number;
  browser: string;
  profile: string;
  windows: { windowId: string; hits: SnapshotTabHit[] }[];
}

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

// Converts a <input type="date"> value to a local timestamp. "to" is made
// exclusive (end of that local day) so the backend's taken_ms < ? works.
function dateInputToMs(value: string, endExclusive: boolean): number | undefined {
  if (!value) return undefined;
  const parts = value.split('-').map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return undefined;
  const [year, month, day] = parts;
  const start = new Date(year, month - 1, day).getTime();
  if (!Number.isFinite(start)) return undefined;
  return endExclusive ? start + 86_400_000 : start;
}

const VIEW_KEY = 'tabvault.timeline.view';

interface TimelineView {
  range: Range;
  browser: string;
  recoveryOnly: boolean;
  fromDate: string;
  toDate: string;
  skipOpen: boolean;
}

function loadTimelineView(): TimelineView {
  const raw = loadStored<Record<string, unknown>>(VIEW_KEY, {});
  const isDate = (v: unknown): v is string =>
    typeof v === 'string' && (v === '' || /^\d{4}-\d{2}-\d{2}$/.test(v));
  return {
    range: typeof raw.range === 'string' && ['all', '24h', '7d', '30d'].includes(raw.range)
      ? (raw.range as Range)
      : 'all',
    browser: typeof raw.browser === 'string' ? raw.browser : '',
    recoveryOnly: raw.recoveryOnly === true,
    fromDate: isDate(raw.fromDate) ? raw.fromDate : '',
    toDate: isDate(raw.toDate) ? raw.toDate : '',
    skipOpen: raw.skipOpen !== false,
  };
}

export default function Timeline({
  notify,
  onNavigate,
}: {
  notify: (msg: string) => void;
  onNavigate?: (screen: Screen) => void;
}) {
  const [initialView] = useState(loadTimelineView);
  const [snapshots, setSnapshots] = useState<SnapshotRow[]>([]);
  const [selected, setSelected] = useState<SnapshotRow | null>(null);
  const [detail, setDetail] = useState<BrowserSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [restoring, setRestoring] = useState(false);
  const [restoringWindow, setRestoringWindow] = useState<string | null>(null);
  const [exportingCsv, setExportingCsv] = useState(false);
  const [skipOpen, setSkipOpen] = useState(initialView.skipOpen);
  const [browser, setBrowser] = useState<string | undefined>(initialView.browser || undefined);
  const [range, setRange] = useState<Range>(initialView.range);
  const [fromDate, setFromDate] = useState(initialView.fromDate);
  const [toDate, setToDate] = useState(initialView.toDate);
  const [recoveryOnly, setRecoveryOnly] = useState(initialView.recoveryOnly);
  const [limit, setLimit] = useState(1000);
  const [compareOpen, setCompareOpen] = useState(false);
  const [compareInitial, setCompareInitial] = useState<{ beforeId: number; afterId: number } | null>(null);
  const closeCompare = useCallback(() => {
    setCompareOpen(false);
    setCompareInitial(null);
  }, []);
  const [snapshotQuery, setSnapshotQuery] = useState('');
  const [hits, setHits] = useState<SnapshotTabHit[]>([]);
  const [hitsLoading, setHitsLoading] = useState(false);
  const [jumpWindowId, setJumpWindowId] = useState<string | null>(null);
  const [changes, setChanges] = useState<Record<number, TimelineChange>>({});
  const [browsers, setBrowsers] = useState<string[]>([]);

  const parentRef = useRef<HTMLDivElement>(null);
  const snapshotSearchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void api
      .snapshotBrowsers()
      .then((list) => setBrowsers(list))
      .catch(() => setBrowsers([]));
  }, []);

  // "/" jumps to the snapshot search box, like in a browser or editor.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== '/' || e.ctrlKey || e.metaKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      const tag = el?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el?.isContentEditable) return;
      e.preventDefault();
      snapshotSearchRef.current?.focus();
      snapshotSearchRef.current?.select();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const browserChoices = useMemo(() => {
    const set = new Set(browsers);
    if (browser) set.add(browser);
    return [...set].sort();
  }, [browsers, browser]);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const customFrom = dateInputToMs(fromDate, false);
      const customTo = dateInputToMs(toDate, true);
      if (customFrom !== undefined && customTo !== undefined && customFrom >= customTo) {
        notify('The "from" date must be on or before the "to" date.');
        setSnapshots([]);
        setSelected(null);
        return;
      }
      const rows = await api.timeline(
        customFrom ?? rangeToFrom(range),
        customTo,
        browser,
        limit,
        0,
      );
      setSnapshots(rows);
      setSelected((cur) => rows.find((r) => r.id === cur?.id) ?? rows[0] ?? null);
    } catch (e) {
      notify(`Could not load timeline: ${String(e)}`);
      setSnapshots([]);
      setSelected(null);
    } finally {
      setLoading(false);
    }
  }, [range, browser, notify, limit, fromDate, toDate]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    storeValue(VIEW_KEY, {
      range,
      browser: browser ?? '',
      recoveryOnly,
      fromDate,
      toDate,
      skipOpen,
    });
  }, [range, browser, recoveryOnly, fromDate, toDate, skipOpen]);

  // Search across stored snapshots (server-side over snapshot tabs).
  useEffect(() => {
    const q = snapshotQuery.trim();
    if (!q) {
      setHits([]);
      setHitsLoading(false);
      return;
    }
    let cancelled = false;
    setHitsLoading(true);
    const timer = setTimeout(() => {
      void api.searchSnapshots(q, 200)
        .then((rows) => {
          if (cancelled) return;
          setHits(rows);
          setHitsLoading(false);
        })
        .catch((e) => {
          if (cancelled) return;
          setHits([]);
          setHitsLoading(false);
          notify(`Snapshot search failed: ${String(e)}`);
        });
    }, 180);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [snapshotQuery, notify]);

  // +added/-removed/~changed counts versus each snapshot's predecessor.
  useEffect(() => {
    if (snapshots.length === 0) {
      setChanges({});
      return;
    }
    let cancelled = false;
    void api.timelineChanges(snapshots.map((s) => s.id))
      .then((rows) => {
        if (cancelled) return;
        const map: Record<number, TimelineChange> = {};
        for (const row of rows) map[row.snapshotId] = row;
        setChanges(map);
      })
      .catch(() => {
        if (!cancelled) setChanges({});
      });
    return () => {
      cancelled = true;
    };
  }, [snapshots]);

  const groupedHits = useMemo<HitSnapshotGroup[]>(() => {
    const bySnapshot = new Map<
      number,
      {
        snapshotId: number;
        takenMs: number;
        browser: string;
        profile: string;
        windows: Map<string, SnapshotTabHit[]>;
      }
    >();
    for (const hit of hits) {
      let snap = bySnapshot.get(hit.snapshotId);
      if (!snap) {
        snap = {
          snapshotId: hit.snapshotId,
          takenMs: hit.takenMs,
          browser: hit.browser,
          profile: hit.profile,
          windows: new Map<string, SnapshotTabHit[]>(),
        };
        bySnapshot.set(hit.snapshotId, snap);
      }
      const bucket = snap.windows.get(hit.windowId) ?? [];
      bucket.push(hit);
      snap.windows.set(hit.windowId, bucket);
    }
    return [...bySnapshot.values()]
      .map((snap) => ({
        snapshotId: snap.snapshotId,
        takenMs: snap.takenMs,
        browser: snap.browser,
        profile: snap.profile,
        windows: [...snap.windows.entries()]
          .map(([windowId, tabHits]) => ({ windowId, hits: tabHits }))
          .sort((a, b) => a.windowId.localeCompare(b.windowId)),
      }))
      .sort((a, b) => b.takenMs - a.takenMs);
  }, [hits]);

  // Scroll the preview to a matched window once its snapshot detail arrives.
  useEffect(() => {
    if (!detail || !jumpWindowId) return;
    const timer = window.setTimeout(() => {
      const el = document.getElementById(`timeline-window-${jumpWindowId}`);
      el?.scrollIntoView({ block: 'nearest' });
    }, 30);
    return () => window.clearTimeout(timer);
  }, [detail, jumpWindowId]);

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
  // visible one instead of leaving stale detail on screen. While a snapshot
  // search is active, a selected hit may be outside the loaded range/list.
  useEffect(() => {
    if (snapshotQuery.trim()) return;
    if (selected && !visible.some((s) => s.id === selected.id)) {
      setJumpWindowId(null);
      setSelected(visible[0] ?? null);
    }
  }, [visible, selected, snapshotQuery]);

  const virtualizer = useVirtualizer({
    count: visible.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 54,
    overscan: 12,
  });

  const restoreMode = (): RestoreMode => ({ newWindow: true, skipOpen });

  const exportSnapshotCsv = () => {
    if (!selected || exportingCsv) return;
    setExportingCsv(true);
    void api.exportSnapshotCsv(selected.id)
      .then((path) => notify(`Snapshot tabs CSV written to ${path}`))
      .catch((e) => notify(`Snapshot export failed: ${String(e)}`))
      .finally(() => setExportingCsv(false));
  };

  const hasCustomView =
    range !== 'all' || browser !== undefined || recoveryOnly || fromDate !== '' || toDate !== '' || !skipOpen;

  const resetView = () => {
    setRange('all');
    setBrowser(undefined);
    setRecoveryOnly(false);
    setFromDate('');
    setToDate('');
    setSkipOpen(true);
  };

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

  const rowFromHit = (hit: SnapshotTabHit): SnapshotRow => ({
    id: hit.snapshotId,
    takenMs: hit.takenMs,
    browser: hit.browser,
    profile: hit.profile,
    tabCount: hit.tabCount,
    windowCount: hit.windowCount,
    reason: hit.reason,
    recoveryPoint: hit.recoveryPoint,
    droppedCount: hit.droppedCount,
  });

  const jumpToHit = (hit: SnapshotTabHit) => {
    const row = snapshots.find((s) => s.id === hit.snapshotId) ?? rowFromHit(hit);
    setSelected(row);
    setJumpWindowId(hit.windowId);
  };

  const previewHitSnapshot = (group: HitSnapshotGroup) => {
    const first = group.windows[0]?.hits[0];
    if (!first) return;
    setJumpWindowId(null);
    setSelected(snapshots.find((s) => s.id === group.snapshotId) ?? rowFromHit(first));
  };

  const compareWithPrevious = (row: SnapshotRow, change: TimelineChange) => {
    setCompareInitial({ beforeId: change.previousSnapshotId, afterId: row.id });
    setCompareOpen(true);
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
            {snapshotQuery.trim()
              ? `${hits.length.toLocaleString()} matching tab${hits.length === 1 ? '' : 's'}${hitsLoading ? ' · searching…' : ''}`
              : `${visible.length.toLocaleString()} of ${snapshots.length.toLocaleString()} snapshots shown — every point in time is restorable`}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', justifyContent: 'flex-end', alignItems: 'center' }}>
          <label className="chip" title="Skip URLs that are already open">
            <input type="checkbox" checked={skipOpen} onChange={(e) => setSkipOpen(e.target.checked)} style={{ marginRight: 6 }} />
            skip already-open
          </label>
          <button
            className="btn"
            disabled={!selected || exportingCsv}
            title="Write snapshot metadata and its captured tabs to exports/ as CSV"
            onClick={exportSnapshotCsv}
          >
            {exportingCsv ? 'Exporting…' : 'Export CSV'}
          </button>
          <button className="btn primary" disabled={!selected || restoring} onClick={() => void restoreAll()}>
            {restoring ? 'Restoring…' : 'Restore this snapshot'}
          </button>
        </div>
      </div>

      <div className="screen-header" style={{ marginTop: -4 }}>
        <input
          ref={snapshotSearchRef}
          type="search"
          placeholder="Search tabs inside snapshots (title, URL, domain)…  (/ to focus)"
          value={snapshotQuery}
          onChange={(e) => setSnapshotQuery(e.target.value)}
          aria-label="Search inside snapshots"
          spellCheck={false}
        />
        {(['all', '24h', '7d', '30d'] as Range[]).map((r) => (
          <button
            key={r}
            className={`chip ${range === r && !fromDate && !toDate ? 'active' : ''}`}
            onClick={() => {
              setRange(r);
              setFromDate('');
              setToDate('');
            }}
          >
            {RANGE_LABEL[r]}
          </button>
        ))}
        <label className="muted" style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5 }}>
          From
          <input
            type="date"
            value={fromDate}
            max={toDate || undefined}
            onChange={(e) => setFromDate(e.target.value)}
            aria-label="Custom date range start"
            style={{ minWidth: 130 }}
          />
        </label>
        <label className="muted" style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5 }}>
          To
          <input
            type="date"
            value={toDate}
            min={fromDate || undefined}
            onChange={(e) => setToDate(e.target.value)}
            aria-label="Custom date range end"
            style={{ minWidth: 130 }}
          />
        </label>
        {(fromDate || toDate) && (
          <button
            className="btn small"
            title="Clear the custom dates and return to the range buttons"
            onClick={() => {
              setFromDate('');
              setToDate('');
            }}
          >
            Clear dates
          </button>
        )}
        {hasCustomView && (
          <button
            className="btn small"
            title="Reset filters, dates, browser and restore options for Timeline"
            onClick={resetView}
          >
            Reset view
          </button>
        )}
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
          {browserChoices.map((b) => (
            <option key={b} value={b}>{b.charAt(0).toUpperCase() + b.slice(1)}</option>
          ))}
        </select>
        <button className="btn small" onClick={() => void load()}>Refresh</button>
        <button
          className="btn small"
          disabled={snapshots.length < 2}
          title={snapshots.length < 2 ? 'Take at least two snapshots to compare' : 'Pick two snapshots and compare their tabs'}
          onClick={() => {
            setCompareInitial(null);
            setCompareOpen(true);
          }}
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
            if (snapshotQuery.trim() || visible.length === 0) return;
            const idx = selected ? Math.max(0, visible.findIndex((s) => s.id === selected.id)) : 0;
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault();
              const step = e.key === 'ArrowDown' ? 1 : -1;
              const next = Math.min(visible.length - 1, Math.max(0, idx + step));
              virtualizer.scrollToIndex(next, { align: 'auto' });
              setJumpWindowId(null);
              setSelected(visible[next]);
            } else if (e.key === 'Home') {
              e.preventDefault();
              virtualizer.scrollToIndex(0, { align: 'start' });
              setJumpWindowId(null);
              setSelected(visible[0]);
            } else if (e.key === 'End') {
              e.preventDefault();
              virtualizer.scrollToIndex(visible.length - 1, { align: 'end' });
              setJumpWindowId(null);
              setSelected(visible[visible.length - 1]);
            } else if (e.key === 'Enter') {
              e.preventDefault();
              void restoreAll();
            }
          }}
        >
          {snapshotQuery.trim() ? (
            hitsLoading && hits.length === 0 ? (
              <div className="empty">
                <h3>Searching snapshots…</h3>
                <p>Looking through recorded tab titles, URLs and domains.</p>
              </div>
            ) : groupedHits.length === 0 ? (
              <div className="empty">
                <h3>No matching tabs in snapshots</h3>
                <p>
                  {snapshots.length === 0
                    ? 'Snapshots are only searchable once recorded. Browse with TabVault recording on and they appear here.'
                    : `No tab title, URL or domain matches “${snapshotQuery.trim()}”. Try a different word.`}
                </p>
              </div>
            ) : (
              <div>
                {groupedHits.map((group) => {
                  const totalHits = group.windows.reduce((n, w) => n + w.hits.length, 0);
                  return (
                    <div key={group.snapshotId}>
                      <div className="group-banner" style={{ position: 'sticky', top: 0, zIndex: 2 }}>
                        <span className="badge source">snapshot #{group.snapshotId}</span>
                        <span style={{ fontWeight: 650 }}>{fmtDateTime(group.takenMs)}</span>
                        <span className="muted" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {group.browser}{group.profile ? ` / ${group.profile}` : ''} · {totalHits} matching tab{totalHits === 1 ? '' : 's'}
                        </span>
                        <button
                          className="btn small"
                          style={{ marginLeft: 'auto', flex: '0 0 auto' }}
                          title="Jump the preview to this snapshot"
                          onClick={() => previewHitSnapshot(group)}
                        >
                          Preview
                        </button>
                      </div>
                      {group.windows.map((win) => (
                        <div key={`${group.snapshotId}-${win.windowId}`}>
                          <div className="compare-section-label">
                            Window #{win.windowId} · {win.hits.length} match{win.hits.length === 1 ? '' : 'es'}
                          </div>
                          {win.hits.map((hit) => {
                            const active = selected?.id === hit.snapshotId && jumpWindowId === hit.windowId;
                            return (
                              <button
                                key={`${hit.snapshotId}-${hit.windowId}-${hit.tabIndex}`}
                                type="button"
                                className="row"
                                aria-label={`Preview ${hit.title || hit.url} in snapshot ${hit.snapshotId}, window ${hit.windowId}`}
                                style={{
                                  width: '100%',
                                  textAlign: 'left',
                                  background: active ? 'var(--accent-soft)' : undefined,
                                }}
                                onClick={() => jumpToHit(hit)}
                              >
                                <Favicon url={hit.url} title={hit.title} />
                                <div className="row-text">
                                  <div className="row-title" title={hit.url}>{hit.title || hit.url}</div>
                                  <div className="row-meta">
                                    <span className="domain">{hit.url}</span>
                                    {hit.pinned && <span className="badge pin">pinned</span>}
                                    {hit.groupName && (
                                      <span className="badge group" style={{ color: groupColor(hit.groupColor) }}>
                                        ● {hit.groupName}
                                      </span>
                                    )}
                                    {hit.recoveryPoint && <span className="badge">recovery point</span>}
                                  </div>
                                </div>
                              </button>
                            );
                          })}
                        </div>
                      ))}
                    </div>
                  );
                })}
              </div>
            )
          ) : visible.length === 0 && !loading ? (
            <div className="empty">
              <h3>No snapshots here</h3>
              <p>{snapshots.length > 0 && recoveryOnly ? 'No recovery points in this range — turn off the filter to see all snapshots.' : 'Snapshots arrive as you browse — every minute and every close — fully offline.'}</p>
              {snapshots.length === 0 && onNavigate && (
                <button className="btn" onClick={() => onNavigate('recover')}>
                  Recover from the past
                </button>
              )}
            </div>
          ) : (
            <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
              {virtualizer.getVirtualItems().map((vi) => {
                const row = visible[vi.index];
                const change = changes[row.id];
                return (
                  <div
                    key={row.id}
                    role="listitem"
                    aria-selected={selected?.id === row.id}
                    className={`snap-row ${selected?.id === row.id ? 'selected' : ''}`}
                    style={{ position: 'absolute', top: 0, left: 0, right: 0, transform: `translateY(${vi.start}px)` }}
                    onClick={() => {
                      setJumpWindowId(null);
                      setSelected(row);
                    }}
                  >
                    <span className="snap-time">{fmtDateTime(row.takenMs)}</span>
                    <span className="snap-meta">
                      {row.recoveryPoint && <span className="badge" style={{ color: '#f5c56b', borderColor: '#f5c56b' }}>recovery point</span>}
                      {' '}{row.tabCount} tab{row.tabCount === 1 ? '' : 's'} · {row.windowCount} win
                      <br />{reasonLabel(row)}
                    </span>
                    {change && (
                      <span
                        className="badge"
                        title={`Compared with previous snapshot: +${change.added} added, -${change.removed} removed${change.changed > 0 ? `, ~${change.changed} changed` : ''}`}
                      >
                        +{change.added} -{change.removed}
                        {change.changed > 0 ? ` ~${change.changed}` : ''}
                      </span>
                    )}
                    {change && (
                      <button
                        className="btn small"
                        style={{ flex: '0 0 auto' }}
                        title="Compare this snapshot with its predecessor"
                        onClick={(e) => {
                          e.stopPropagation();
                          compareWithPrevious(row, change);
                        }}
                      >
                        Compare prev
                      </button>
                    )}
                  </div>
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
              {detail.windows.map((window) => {
                const jumped = jumpWindowId === window.windowId;
                return (
                  <div
                    key={window.windowId}
                    id={`timeline-window-${window.windowId}`}
                    style={{
                      marginBottom: 18,
                      borderRadius: 8,
                      outline: jumped ? '2px solid var(--accent)' : undefined,
                      outlineOffset: 2,
                    }}
                  >
                    <div className="group-banner" style={{ borderRadius: 8, marginBottom: 6 }}>
                      Window #{window.windowId}{window.focused ? ' · focused' : ''}{window.incognito ? ' · incognito' : ''}
                      {jumped && <span className="badge source">search match</span>}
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
                          title="Copy this URL to the clipboard"
                          onClick={() =>
                            void copyToClipboard(tab.url)
                              .then(() => notify('URL copied to the clipboard.'))
                              .catch((e) => notify(`Could not copy URL: ${String(e)}`))
                          }
                        >
                          Copy
                        </button>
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
                );
              })}
            </>
          )}
        </div>
      </div>

      <SnapshotCompare
        open={compareOpen}
        snapshots={snapshots}
        notify={notify}
        onClose={closeCompare}
        initialBeforeId={compareInitial?.beforeId ?? null}
        initialAfterId={compareInitial?.afterId ?? null}
      />
    </div>
  );
}
