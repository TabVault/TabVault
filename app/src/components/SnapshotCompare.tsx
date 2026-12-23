// Snapshot comparison: pick a before and after snapshot, then inspect tabs
// added, removed, or changed (URL, title, pin, group, order) grouped by window.
// Every side can be opened in the browser or restored directly.

import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import {
  api,
  type ComparisonChange,
  type ComparisonSide,
  type ComparisonTab,
  type SnapshotComparison,
  type SnapshotRow,
} from '../api';
import { Favicon, fmtDateTime, groupColor, copyToClipboard, useFocusTrap } from './Shared';
import { notifyRestoreResult } from './restoreFeedback';

function fieldLabel(field: string): string {
  switch (field) {
    case 'url': return 'URL';
    case 'title': return 'Title';
    case 'pinned': return 'Pinned';
    case 'group': return 'Group';
    case 'index': return 'Order';
    default: return field;
  }
}

function snapshotOption(row: SnapshotRow): string {
  const parts = [fmtDateTime(row.takenMs), `${row.tabCount} tab${row.tabCount === 1 ? '' : 's'}`];
  if (row.recoveryPoint) parts.push('recovery point');
  parts.push(row.browser);
  return parts.join(' · ');
}

function tabMeta(tab: ComparisonTab) {
  return (
    <>
      <span className="domain">{tab.url}</span>
      {tab.pinned && <span className="badge pin">pinned</span>}
      {tab.groupName && (
        <span className="badge group" style={{ color: groupColor(tab.groupColor) }}>
          ● {tab.groupName}
        </span>
      )}
    </>
  );
}

export default function SnapshotCompare({
  open,
  snapshots,
  notify,
  onClose,
  initialBeforeId,
  initialAfterId,
}: {
  open: boolean;
  snapshots: SnapshotRow[];
  notify: (msg: string) => void;
  onClose: () => void;
  initialBeforeId?: number | null;
  initialAfterId?: number | null;
}) {
  const [beforeId, setBeforeId] = useState<number | null>(null);
  const [afterId, setAfterId] = useState<number | null>(null);
  const [result, setResult] = useState<SnapshotComparison | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [workingTab, setWorkingTab] = useState<string | null>(null);
  const [exporting, setExporting] = useState<'html' | 'json' | 'csv' | 'print' | null>(null);
  const beforeSelect = useRef<HTMLSelectElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  useFocusTrap(open, panelRef, onClose);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setResult(null);
    setError(null);
    setWorkingTab(null);
    setExporting(null);
    setLoading(false);
    setAfterId(initialAfterId ?? snapshots[0]?.id ?? null);
    setBeforeId(initialBeforeId ?? snapshots[1]?.id ?? snapshots[0]?.id ?? null);
    requestAnimationFrame(() => beforeSelect.current?.focus());
    // "Compare with previous" opens with both sides pre-selected and already
    // runs the comparison; the plain "Compare snapshots…" picker waits.
    if (
      initialBeforeId != null &&
      initialAfterId != null &&
      initialBeforeId !== initialAfterId
    ) {
      setLoading(true);
      void api.compareSnapshots(initialBeforeId, initialAfterId)
        .then((rows) => {
          if (!cancelled) setResult(rows);
        })
        .catch((e) => {
          if (!cancelled) setError(String(e));
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [open, snapshots, initialBeforeId, initialAfterId]);

  const runCompare = useCallback(async () => {
    if (beforeId === null || afterId === null) {
      setError('Pick a snapshot for both sides.');
      return;
    }
    if (beforeId === afterId) {
      setError('Pick two different snapshots to compare.');
      return;
    }
    setLoading(true);
    setError(null);
    setResult(null);
    try {
      setResult(await api.compareSnapshots(beforeId, afterId));
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, [beforeId, afterId]);

  const onPickerKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && beforeId !== null && afterId !== null && !loading) {
      e.preventDefault();
      void runCompare();
    }
  };

  const openTab = (tab: ComparisonTab) => {
    void api.openUrl(tab.url)
      .then(() => notify('Opened in your browser.'))
      .catch((e) => notify(`Could not open URL: ${String(e)}`));
  };

  const copyTabUrl = (tab: ComparisonTab) => {
    void copyToClipboard(tab.url)
      .then(() => notify('URL copied to the clipboard.'))
      .catch((e) => notify(`Could not copy URL: ${String(e)}`));
  };

  const restoreTab = (tab: ComparisonTab) => {
    const key = `${tab.snapshotId}:${tab.windowId}:${tab.tabIndex}`;
    if (workingTab !== null) return;
    setWorkingTab(key);
    void notifyRestoreResult(
      notify,
      api.restoreSnapshotTab(tab.snapshotId, tab.windowId, tab.tabIndex, {
        newWindow: true,
        skipOpen: false,
      }),
      1,
    ).finally(() => setWorkingTab(null));
  };

  const exportReport = (format: 'html' | 'json' | 'csv' | 'print') => {
    if (!result || exporting !== null) return;
    setExporting(format);
    void api.exportComparison(result.before.id, result.after.id, format)
      .then(async (path) => {
        if (format === 'print') {
          notify(`Print layout written to ${path} — opening it for printing.`);
          try {
            await api.openUrl(path);
          } catch (e) {
            notify(`Could not open the print layout: ${String(e)}`);
          }
        } else {
          notify(`Comparison report written to ${path}`);
        }
      })
      .catch((e) => notify(`Could not export report: ${String(e)}`))
      .finally(() => setExporting(null));
  };

  const actions = (tab: ComparisonTab) => {
    const key = `${tab.snapshotId}:${tab.windowId}:${tab.tabIndex}`;
    return (
      <div className="compare-actions">
        <button className="btn small" title="Open this URL in your default browser" onClick={() => openTab(tab)}>
          Open
        </button>
        <button className="btn small" title="Copy this URL to the clipboard" onClick={() => copyTabUrl(tab)}>
          Copy
        </button>
        <button
          className="btn small"
          title="Restore this tab from its snapshot into a new window"
          disabled={workingTab !== null}
          onClick={() => restoreTab(tab)}
        >
          {workingTab === key ? 'Restoring…' : 'Restore'}
        </button>
      </div>
    );
  };

  const renderTab = (tab: ComparisonTab, kind: 'added' | 'removed') => (
    <div key={`${kind}-${tab.snapshotId}-${tab.windowId}-${tab.tabIndex}`} className="compare-tab">
      <Favicon url={tab.url} title={tab.title} />
      <div className="row-text">
        <div className="row-title" title={tab.url}>{tab.title || tab.url}</div>
        <div className="row-meta">{tabMeta(tab)}</div>
      </div>
      {actions(tab)}
    </div>
  );

  const renderChange = (change: ComparisonChange, index: number) => (
    <div key={`changed-${change.windowId}-${index}`} className="compare-change">
      <div className="compare-change-head">
        <span className="badge" style={{ color: 'var(--warn)' }}>changed</span>
        {change.fields.map((f) => (
          <span key={f} className="badge group">{fieldLabel(f)}</span>
        ))}
      </div>
      <div className="compare-values">
        <span className="field-label" />
        <span className="field-label">Before</span>
        <span className="field-label">After</span>
        {change.values.map((value) => (
          <Fragment key={value.field}>
            <span className="field-label">{fieldLabel(value.field)}</span>
            <span className="compare-value before">{value.before}</span>
            <span className="compare-value after">{value.after}</span>
          </Fragment>
        ))}
      </div>
      <div className="compare-sides">
        <div>
          <span className="muted">Before ({fmtDateTime(result?.before.takenMs)})</span>
          {actions(change.before)}
        </div>
        <div>
          <span className="muted">After ({fmtDateTime(result?.after.takenMs)})</span>
          {actions(change.after)}
        </div>
      </div>
    </div>
  );

  const totals = result
    ? result.windows.reduce(
        (acc, w) => ({
          added: acc.added + w.added.length,
          removed: acc.removed + w.removed.length,
          changed: acc.changed + w.changed.length,
        }),
        { added: 0, removed: 0, changed: 0 },
      )
    : null;

  const copySummary = () => {
    if (!result || !totals) return;
    const side = (label: string, s: ComparisonSide) =>
      `${label}: ${fmtDateTime(s.takenMs)} · ${s.browser}${s.profile ? ` / ${s.profile}` : ''} · ${s.tabCount} tabs / ${s.windowCount} windows`;
    const lines = [
      'TabVault snapshot comparison',
      side('Before', result.before),
      side('After', result.after),
      `Totals: ${totals.added} added · ${totals.removed} removed · ${totals.changed} changed across ${result.windows.length} window${result.windows.length === 1 ? '' : 's'}`,
    ];
    void copyToClipboard(lines.join('\n'))
      .then(() => notify('Comparison summary copied to the clipboard.'))
      .catch((e) => notify(`Could not copy summary: ${String(e)}`));
  };

  if (!open) return null;

  return (
    <div
      className="overlay compare-overlay"
      role="dialog"
      aria-modal="true"
      aria-label="Compare snapshots"
      onClick={onClose}
    >
      <div
        ref={panelRef}
        tabIndex={-1}
        className="compare-panel"
        style={{ outline: 'none' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="compare-head">
          <div>
            <h2>Compare snapshots</h2>
            <div className="screen-sub">
              Pick a before and an after snapshot. Tabs are grouped by window, with each side's exact value.
            </div>
          </div>
          <button className="btn small" onClick={onClose}>Close</button>
        </div>

        <div className="compare-controls">
          <label>
            Before (older)
            <select
              ref={beforeSelect}
              value={beforeId ?? ''}
              onChange={(e) => setBeforeId(e.target.value ? Number(e.target.value) : null)}
              onKeyDown={onPickerKeyDown}
              aria-label="Before snapshot"
            >
              {snapshots.map((s) => (
                <option key={s.id} value={s.id}>{snapshotOption(s)}</option>
              ))}
              {initialBeforeId != null && !snapshots.some((s) => s.id === initialBeforeId) && (
                <option value={initialBeforeId}>Snapshot #{initialBeforeId} · previous</option>
              )}
            </select>
          </label>
          <button
            className="btn small"
            title="Swap before and after"
            onClick={() => {
              setBeforeId(afterId);
              setAfterId(beforeId);
            }}
          >
            ⇄ Swap
          </button>
          <label>
            After (newer)
            <select
              value={afterId ?? ''}
              onChange={(e) => setAfterId(e.target.value ? Number(e.target.value) : null)}
              onKeyDown={onPickerKeyDown}
              aria-label="After snapshot"
            >
              {snapshots.map((s) => (
                <option key={s.id} value={s.id}>{snapshotOption(s)}</option>
              ))}
              {initialAfterId != null && !snapshots.some((s) => s.id === initialAfterId) && (
                <option value={initialAfterId}>Snapshot #{initialAfterId}</option>
              )}
            </select>
          </label>
          <button
            className="btn primary"
            disabled={loading || beforeId === null || afterId === null}
            onClick={() => void runCompare()}
          >
            {loading ? 'Comparing…' : 'Compare'}
          </button>
        </div>

        {error && <div className="compare-error" role="alert">{error}</div>}

        <div className="compare-body">
          {!result && !loading && !error && (
            <div className="compare-empty">
              <h3>Choose two snapshots</h3>
              <p>Added tabs, removed tabs and changed URL / title / pin / group / order will appear here.</p>
            </div>
          )}
          {loading && <div className="compare-empty">Comparing snapshots…</div>}
          {result && (
            <>
              <div className="compare-summary">
                <span>
                  <b>Before:</b> {fmtDateTime(result.before.takenMs)} · {result.before.browser}
                  {result.before.profile ? ` / ${result.before.profile}` : ''} · {result.before.tabCount} tabs / {result.before.windowCount} windows
                </span>
                <span>
                  <b>After:</b> {fmtDateTime(result.after.takenMs)} · {result.after.browser}
                  {result.after.profile ? ` / ${result.after.profile}` : ''} · {result.after.tabCount} tabs / {result.after.windowCount} windows
                </span>
                {(result.before.browser !== result.after.browser ||
                  result.before.profile !== result.after.profile) && (
                  <span style={{ width: '100%', color: 'var(--warn)' }}>
                    These snapshots come from different browsers or profiles — added/removed rows may reflect the
                    profile change rather than real browsing changes.
                  </span>
                )}
                {totals && (
                  <span style={{ width: '100%' }}>
                    <b>Totals:</b> {totals.added} added · {totals.removed} removed · {totals.changed} changed across{' '}
                    {result.windows.length} window{result.windows.length === 1 ? '' : 's'}
                  </span>
                )}
              </div>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', marginBottom: 12 }}>
                <button
                  className="btn small"
                  disabled={exporting !== null}
                  title="Write a self-contained report to the exports folder"
                  onClick={() => exportReport('html')}
                >
                  {exporting === 'html' ? 'Exporting…' : 'Export HTML report'}
                </button>
                <button
                  className="btn small"
                  disabled={exporting !== null}
                  title="Write the comparison as JSON to the exports folder"
                  onClick={() => exportReport('json')}
                >
                  {exporting === 'json' ? 'Exporting…' : 'Export JSON report'}
                </button>
                <button
                  className="btn small"
                  disabled={exporting !== null}
                  title="Write added/removed/changed rows as CSV with before/after values"
                  onClick={() => exportReport('csv')}
                >
                  {exporting === 'csv' ? 'Exporting…' : 'Export CSV report'}
                </button>
                <button
                  className="btn small"
                  disabled={exporting !== null}
                  title="Write a print-friendly HTML layout and open it for printing"
                  onClick={() => exportReport('print')}
                >
                  {exporting === 'print' ? 'Preparing…' : 'Print report'}
                </button>
                <button
                  className="btn small"
                  title="Copy a plain-text summary of this comparison to the clipboard"
                  onClick={copySummary}
                >
                  Copy summary
                </button>
                <button
                  className="btn small"
                  title="Open the exports folder in File Explorer"
                  onClick={() =>
                    void api.exportOpenFolder().catch((e) => notify(`Could not open exports folder: ${String(e)}`))
                  }
                >
                  Open exports folder
                </button>
              </div>
              {result.windows.length === 0 ? (
                <div className="compare-empty">
                  <h3>No differences</h3>
                  <p>Both snapshots contain the same tabs, titles, pins, groups and order.</p>
                </div>
              ) : (
                result.windows.map((window) => (
                  <section key={window.windowId} className="compare-window">
                    <div className="compare-window-head">
                      <span className="badge source">window #{window.windowId}</span>
                      {window.windowAdded && <span className="badge source">window added</span>}
                      {window.windowRemoved && <span className="badge low">window removed</span>}
                      <span className="muted" style={{ marginLeft: 'auto' }}>
                        {window.added.length} added · {window.removed.length} removed · {window.changed.length} changed
                      </span>
                    </div>
                    {window.added.length > 0 && (
                      <>
                        <div className="compare-section-label">Added in the later snapshot</div>
                        {window.added.map((tab) => renderTab(tab, 'added'))}
                      </>
                    )}
                    {window.removed.length > 0 && (
                      <>
                        <div className="compare-section-label">Removed in the later snapshot</div>
                        {window.removed.map((tab) => renderTab(tab, 'removed'))}
                      </>
                    )}
                    {window.changed.length > 0 && (
                      <>
                        <div className="compare-section-label">Changed</div>
                        {window.changed.map(renderChange)}
                      </>
                    )}
                  </section>
                ))
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
