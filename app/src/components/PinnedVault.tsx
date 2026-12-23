// Pinned Tabs Vault: every site ever pinned — with one-click restore of the
// exact pinned setup, a per-row restore, and two bulk scopes: "currently
// pinned" (your live pins) and "everything ever pinned" (full history).

import { useCallback, useEffect, useMemo, useState } from 'react';
import { api, type PinnedSiteRow, type RestoreMode } from '../api';
import { Favicon, fmtDate, groupColor, copyToClipboard, loadStored, storeValue } from './Shared';
import { notifyRestoreResult } from './restoreFeedback';
import ActionMenu from './ActionMenu';

type SortOrder = 'last' | 'first' | 'pins' | 'title' | 'domain';

const VIEW_KEY = 'tabvault.pinned.view';

interface PinnedView {
  skipOpen: boolean;
  newWindow: boolean;
  browser: string;
  currentOnly: boolean;
  sort: SortOrder;
}

function loadPinnedView(): PinnedView {
  const raw = loadStored<Record<string, unknown>>(VIEW_KEY, {});
  return {
    skipOpen: raw.skipOpen !== false,
    newWindow: raw.newWindow !== false,
    browser: typeof raw.browser === 'string' ? raw.browser : '',
    currentOnly: raw.currentOnly === true,
    sort: typeof raw.sort === 'string' && ['last', 'first', 'pins', 'title', 'domain'].includes(raw.sort)
      ? (raw.sort as SortOrder)
      : 'last',
  };
}

export default function PinnedVault({ notify }: { notify: (msg: string) => void }) {
  const [initialView] = useState(loadPinnedView);
  const [sites, setSites] = useState<PinnedSiteRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [skipOpen, setSkipOpen] = useState(initialView.skipOpen);
  const [newWindow, setNewWindow] = useState(initialView.newWindow);
  const [query, setQuery] = useState('');
  const [browser, setBrowser] = useState<string | undefined>(initialView.browser || undefined);
  const [currentOnly, setCurrentOnly] = useState(initialView.currentOnly);
  const [sort, setSort] = useState<SortOrder>(initialView.sort);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [bulkWorking, setBulkWorking] = useState(false);
  const [exportingCsv, setExportingCsv] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const list = await api.pinnedVault();
      setSites(list);
      setSelected((prev) => {
        const next = new Set<number>();
        for (const site of list) if (prev.has(site.id)) next.add(site.id);
        return next;
      });
    } catch (e) {
      notify(`Could not load pinned vault: ${String(e)}`);
      setSites([]);
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    storeValue(VIEW_KEY, {
      skipOpen,
      newWindow,
      browser: browser ?? '',
      currentOnly,
      sort,
    });
  }, [skipOpen, newWindow, browser, currentOnly, sort]);

  const hasCustomView = sort !== 'last' || browser !== undefined || currentOnly || !newWindow || !skipOpen;

  const resetView = () => {
    setSort('last');
    setBrowser(undefined);
    setCurrentOnly(false);
    setNewWindow(true);
    setSkipOpen(true);
  };

  const currentPins = useMemo(() => sites.filter((s) => s.currentlyPinned), [sites]);
  const browsers = useMemo(() => [...new Set(sites.map((s) => s.browser))].sort(), [sites]);
  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    const filtered = sites.filter((s) => {
      if (currentOnly && !s.currentlyPinned) return false;
      if (browser && s.browser !== browser) return false;
      if (!q) return true;
      return (
        s.url.toLowerCase().includes(q) ||
        s.domain.toLowerCase().includes(q) ||
        s.title.toLowerCase().includes(q) ||
        (s.groupName ?? '').toLowerCase().includes(q)
      );
    });
    return [...filtered].sort((a, b) => {
      switch (sort) {
        case 'first':
          return a.firstPinnedMs - b.firstPinnedMs;
        case 'pins':
          return b.pinCount - a.pinCount || b.lastPinnedMs - a.lastPinnedMs;
        case 'title':
          return (a.title || a.domain).localeCompare(b.title || b.domain);
        case 'domain':
          return a.domain.localeCompare(b.domain) || b.lastPinnedMs - a.lastPinnedMs;
        case 'last':
        default:
          return b.lastPinnedMs - a.lastPinnedMs;
      }
    });
  }, [sites, query, browser, currentOnly, sort]);

  const mode: RestoreMode = { newWindow, skipOpen };

  const repinCurrent = () => {
    if (currentPins.length === 0) {
      notify('No sites are currently pinned in your browsers. Use "Re-pin everything ever pinned" to restore from history.');
      return;
    }
    void notifyRestoreResult(notify, api.repinAll(mode, 'current'), currentPins.length);
  };

  const repinAllEver = () => {
    if (sites.length === 0) return;
    if (
      !window.confirm(
        `Re-pin all ${sites.length} pinned site${sites.length === 1 ? '' : 's'} ever recorded, opening them pinned in your browser?`,
      )
    ) {
      return;
    }
    void notifyRestoreResult(notify, api.repinAll(mode, 'all'), sites.length);
  };

  const exportCsv = () => {
    if (exportingCsv || sites.length === 0) return;
    setExportingCsv(true);
    void api
      .exportPinnedCsv()
      .then((path) => notify(`Pinned-site history CSV written to ${path}`))
      .catch((e) => notify(`Pinned CSV export failed: ${String(e)}`))
      .finally(() => setExportingCsv(false));
  };

  const restoreOne = (site: PinnedSiteRow) => {
    void notifyRestoreResult(notify, api.restorePinnedSite(site.id, mode), 1);
  };

  const toggleSelected = (id: number) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectVisible = () => {
    setSelected((prev) => {
      const next = new Set(prev);
      for (const site of visible) next.add(site.id);
      return next;
    });
  };

  const clearSelection = () => setSelected(new Set());

  const restoreSelected = () => {
    if (bulkWorking || selected.size === 0) return;
    const ids = [...selected];
    if (ids.length > 20 && !window.confirm(`Restore ${ids.length} pinned sites in your browser?`)) {
      return;
    }
    setBulkWorking(true);
    void notifyRestoreResult(notify, api.restorePinnedSites(ids, mode), ids.length)
      .finally(() => setBulkWorking(false));
  };

  const copyUrl = (site: PinnedSiteRow) => {
    void copyToClipboard(site.url)
      .then(() => notify('URL copied to the clipboard.'))
      .catch((e) => notify(`Could not copy URL: ${String(e)}`));
  };

  const copyTitle = (site: PinnedSiteRow) => {
    void copyToClipboard(site.title || site.url)
      .then(() => notify('Title copied to the clipboard.'))
      .catch((e) => notify(`Could not copy title: ${String(e)}`));
  };

  const openSite = (site: PinnedSiteRow) => {
    void api.openUrl(site.url)
      .then(() => notify('Opened in your browser.'))
      .catch((e) => notify(`Could not open URL: ${String(e)}`));
  };

  const copyVisibleUrls = () => {
    if (visible.length === 0) return;
    void copyToClipboard(visible.map((s) => s.url).join('\n'))
      .then(() => notify(`Copied ${visible.length} URL${visible.length === 1 ? '' : 's'} to the clipboard.`))
      .catch((e) => notify(`Could not copy URLs: ${String(e)}`));
  };

  return (
    <div className="screen">
      <div className="screen-header" style={{ justifyContent: 'space-between' }}>
        <div>
          <h1>Pinned Tabs Vault</h1>
          <div className="screen-sub">
            {currentPins.length} currently pinned · {sites.length} site{sites.length === 1 ? '' : 's'} in your full pin history
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap', justifyContent: 'flex-end' }}>
        <label className="chip" title="Open the restored tabs in a new window">
          <input type="checkbox" checked={newWindow} onChange={(e) => setNewWindow(e.target.checked)} style={{ marginRight: 6 }} />
          new window
        </label>
        <label className="chip" title="Skip URLs that are already open">
          <input type="checkbox" checked={skipOpen} onChange={(e) => setSkipOpen(e.target.checked)} style={{ marginRight: 6 }} />
          skip already-open
        </label>
        {hasCustomView && (
          <button
            className="btn small"
            title="Reset sort, filters and restore options for Pinned Vault"
            onClick={resetView}
          >
            Reset view
          </button>
        )}
          <button
            className="btn primary"
            onClick={repinCurrent}
            disabled={currentPins.length === 0}
            title={currentPins.length === 0 ? 'Nothing is currently pinned in your browsers' : `Re-open your ${currentPins.length} currently-pinned site(s), pinned`}
          >
            Re-pin currently pinned ({currentPins.length})
          </button>
          <button
            className="btn"
            onClick={repinAllEver}
            disabled={sites.length === 0}
            title="Re-open everything the vault has ever recorded as pinned, pinned, with original groups"
          >
            Re-pin everything ever pinned ({sites.length})
          </button>
        </div>
      </div>

      <div className="screen-header" style={{ marginTop: -4 }}>
        <input
          type="search"
          placeholder="Filter by title, URL, domain or group…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Filter pinned sites"
        />
        <select value={browser ?? ''} onChange={(e) => setBrowser(e.target.value || undefined)} aria-label="Browser">
          <option value="">All browsers</option>
          {browsers.map((b) => (
            <option key={b} value={b}>{b.charAt(0).toUpperCase() + b.slice(1)}</option>
          ))}
        </select>
        <select value={sort} onChange={(e) => setSort(e.target.value as SortOrder)} aria-label="Sort pinned sites">
          <option value="last">Recently pinned</option>
          <option value="first">First pinned</option>
          <option value="pins">Most pinned</option>
          <option value="title">Title A–Z</option>
          <option value="domain">Domain A–Z</option>
        </select>
        <button
          className={`chip ${currentOnly ? 'active' : ''}`}
          aria-pressed={currentOnly}
          onClick={() => setCurrentOnly((v) => !v)}
        >
          Currently pinned only
        </button>
        <button
          className="btn small"
          disabled={visible.length === 0}
          title="Copy all URLs currently shown, one per line"
          onClick={copyVisibleUrls}
        >
          Copy URLs
        </button>
        <button
          className="btn small"
          disabled={visible.length === 0}
          title="Select every pinned site currently shown"
          onClick={selectVisible}
        >
          Select all visible
        </button>
        {selected.size > 0 && (
          <>
            <button
              className="btn small primary"
              disabled={bulkWorking}
              title={`Restore ${selected.size} selected pinned site(s) with the current options`}
              onClick={restoreSelected}
            >
              {bulkWorking ? 'Restoring…' : `Restore selected (${selected.size})`}
            </button>
            <button className="btn small" disabled={bulkWorking} onClick={clearSelection}>
              Clear selection
            </button>
          </>
        )}
        <button
          className="btn small"
          disabled={sites.length === 0 || exportingCsv}
          title="Write the pinned-site history to exports/ as CSV"
          onClick={exportCsv}
        >
          {exportingCsv ? 'Exporting…' : 'Export CSV'}
        </button>
        <button className="btn small" onClick={() => void load()}>Refresh</button>
        <span className="muted" style={{ marginLeft: 'auto', fontSize: 11.5 }}>
          Showing {visible.length.toLocaleString()} of {sites.length.toLocaleString()}
        </span>
      </div>

      {visible.length === 0 && !loading ? (
        <div className="empty">
          <h3>{sites.length === 0 ? 'No pinned sites recorded yet' : 'No pinned sites match this filter'}</h3>
          <p>
            {sites.length === 0
              ? 'Pin a tab in any browser and it will appear here with its pin history — restore any of them pinned, at any time.'
              : 'Try clearing the search box or turning off “Currently pinned only”. Your full pin history is still here.'}
          </p>
        </div>
      ) : (
        <div
          className="list"
          style={{
            padding: 12,
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(340px, 1fr))',
            gap: 10,
            alignContent: 'start',
            overflow: 'auto',
          }}
        >
          {visible.map((site) => (
            <div key={site.id} className="card" style={{ display: 'flex', gap: 12, alignItems: 'center' }}>
              <input
                type="checkbox"
                checked={selected.has(site.id)}
                onChange={() => toggleSelected(site.id)}
                aria-label={`Select ${site.title || site.domain} for bulk restore`}
              />
              <Favicon url={site.url} title={site.title} />
              <div className="row-text" style={{ flex: 1 }}>
                <div className="row-title" title={site.url}>{site.title || site.url}</div>
                <div className="row-meta">
                  <span className="domain">{site.domain}</span>
                  <span className="badge">{site.browser}</span>
                  {site.currentlyPinned && <span className="badge pin">currently pinned</span>}
                  {site.groupName && (
                    <span className="badge group" style={{ color: groupColor(site.groupColor) }}>
                      ● {site.groupName}
                    </span>
                  )}
                </div>
                <div className="row-meta">
                  <span>first pinned {fmtDate(site.firstPinnedMs)}</span>
                  <span>last pinned {fmtDate(site.lastPinnedMs)}</span>
                  <span>{site.pinCount}×</span>
                </div>
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <button className="btn small" title="Open this site, pinned" onClick={() => restoreOne(site)}>
                  Restore
                </button>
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
                <button
                  className="btn small"
                  title="Copy this URL to the clipboard"
                  onClick={() => copyUrl(site)}
                >
                  Copy
                </button>
                <ActionMenu
                  label={`More actions for ${site.title || site.domain}`}
                  actions={[
                    { label: 'Open in browser', onSelect: () => openSite(site) },
                    { label: 'Copy URL', onSelect: () => copyUrl(site) },
                    { label: 'Copy title', onSelect: () => copyTitle(site) },
                    {
                      label: 'Restore pinned',
                      onSelect: () => restoreOne(site),
                      title: 'Open this site with the current restore options',
                    },
                  ]}
                />
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
