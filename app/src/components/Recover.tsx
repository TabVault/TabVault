// Recover from the past: auto-detect every browser profile on this machine and
// let the user import what they already lost — no browser extension required.

import { useEffect, useMemo, useState } from 'react';
import { api, type DetectedProfileInfo, type ImportOutcome, type SessionFileInfo } from '../api';
import { fmtDateTime, loadStored, storeValue } from './Shared';

function kindLabel(kind: string): string {
  switch (kind) {
    case 'session_tabs': return 'Tabs (recently closed)';
    case 'session_session': return 'Session (full state)';
    case 'firefox_sessionstore': return 'Firefox sessionstore';
    case 'chromium_history': return 'Chrome/Edge history';
    case 'firefox_places': return 'Firefox history';
    default: return kind;
  }
}

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

const VIEW_KEY = 'tabvault.recover.view';

type KindFilter = 'all' | 'session' | 'history';

function loadRecoverView(): { filter: string; kindFilter: KindFilter } {
  const raw = loadStored<Record<string, unknown>>(VIEW_KEY, {});
  return {
    filter: typeof raw.filter === 'string' ? raw.filter.slice(0, 200) : '',
    kindFilter: raw.kindFilter === 'session' || raw.kindFilter === 'history' ? raw.kindFilter : 'all',
  };
}

export default function Recover({ notify }: { notify: (msg: string) => void }) {
  const [initialView] = useState(loadRecoverView);
  const [profiles, setProfiles] = useState<DetectedProfileInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [busyFile, setBusyFile] = useState<string | null>(null);
  const [imported, setImported] = useState<ImportOutcome[]>([]);
  const [importFailures, setImportFailures] = useState<{ file: string; error: string }[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [batchProgress, setBatchProgress] = useState<{ current: number; total: number; file: string } | null>(null);
  const [filter, setFilter] = useState(initialView.filter);
  const [kindFilter, setKindFilter] = useState<KindFilter>(initialView.kindFilter);

  const scan = async () => {
    setLoading(true);
    try {
      setProfiles(await api.detectProfiles());
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void scan();
  }, []);

  useEffect(() => {
    storeValue(VIEW_KEY, { filter, kindFilter });
  }, [filter, kindFilter]);

  const clearFilters = () => {
    setFilter('');
    setKindFilter('all');
  };

  const importFile = async (file: SessionFileInfo, browser: string, profile: string) => {
    if (busyFile !== null || batchProgress !== null) return;
    setBusyFile(file.path);
    try {
      const outcome =
        file.kind === 'chromium_history' || file.kind === 'firefox_places'
          ? await api.importHistoryFile(file.path, browser, profile)
          : await api.importSessionFile(file.path, browser, profile);
      setImported((prev) => [outcome, ...prev]);
      notify(`Imported ${outcome.itemsImported} entr${outcome.itemsImported === 1 ? 'y' : 'ies'} from ${outcome.file}.`);
    } catch (e) {
      setImportFailures((prev) => [...prev, { file: file.name, error: String(e) }]);
      notify(`Import failed: ${String(e)}`);
    } finally {
      setBusyFile(null);
    }
  };

  const toggleSelected = (path: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const allFiles = useMemo(
    () =>
      profiles.flatMap((profile) =>
        profile.files.map((file) => ({
          file,
          browser: profile.browser,
          profile: profile.profileDir,
        })),
      ),
    [profiles],
  );

  const importSelected = async () => {
    if (busyFile !== null || batchProgress !== null) return;
    const chosen = allFiles.filter((entry) => selected.has(entry.file.path));
    if (chosen.length === 0) return;
    const ok = window.confirm(
      `Import ${chosen.length} file${chosen.length === 1 ? '' : 's'}?\n\n` +
        `Each file keeps its existing dedupe rules. A failure is reported without stopping the rest of the batch. ` +
        `Files are copied before reading; the browser is never touched.`,
    );
    if (!ok) return;
    setImportFailures([]);
    let succeeded = 0;
    let failed = 0;
    for (let i = 0; i < chosen.length; i++) {
      const { file, browser, profile } = chosen[i];
      setBatchProgress({ current: i + 1, total: chosen.length, file: file.name });
      setBusyFile(file.path);
      try {
        const outcome =
          file.kind === 'chromium_history' || file.kind === 'firefox_places'
            ? await api.importHistoryFile(file.path, browser, profile)
            : await api.importSessionFile(file.path, browser, profile);
        setImported((prev) => [outcome, ...prev]);
        succeeded++;
      } catch (e) {
        failed++;
        setImportFailures((prev) => [...prev, { file: file.name, error: String(e) }]);
      }
    }
    setBusyFile(null);
    setBatchProgress(null);
    setSelected(new Set());
    notify(`Batch import finished: ${succeeded} succeeded${failed > 0 ? `, ${failed} failed` : ''}.`);
  };

  const isHistoryKind = (kind: string) => kind === 'chromium_history' || kind === 'firefox_places';

  const visibleFiles = (p: DetectedProfileInfo): SessionFileInfo[] => {
    const q = filter.trim().toLowerCase();
    const profileMatches =
      !q ||
      p.browser.toLowerCase().includes(q) ||
      p.profileDir.toLowerCase().includes(q) ||
      (p.displayName ?? '').toLowerCase().includes(q);
    return p.files.filter((file) => {
      const history = isHistoryKind(file.kind);
      if (kindFilter === 'session' && history) return false;
      if (kindFilter === 'history' && !history) return false;
      if (profileMatches) return true;
      return (
        file.name.toLowerCase().includes(q) ||
        kindLabel(file.kind).toLowerCase().includes(q)
      );
    });
  };

  const filteredProfiles = useMemo(() => {
    return profiles
      .map((profile) => ({ profile, files: visibleFiles(profile) }))
      .filter((entry) => entry.files.length > 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profiles, filter, kindFilter]);

  const totalFiles = profiles.reduce((n, p) => n + visibleFiles(p).length, 0);

  const visiblePaths = useMemo(
    () => filteredProfiles.flatMap(({ files }) => files.map((file) => file.path)),
    [filteredProfiles],
  );

  const selectVisible = () => {
    setSelected((prev) => {
      const next = new Set(prev);
      for (const path of visiblePaths) next.add(path);
      return next;
    });
  };

  const clearSelection = () => setSelected(new Set());

  return (
    <div className="screen">
      <div className="screen-header" style={{ justifyContent: 'space-between' }}>
        <div>
          <h1>Recover from the past</h1>
          <div className="screen-sub">
            Reads the browser's own session files directly — no reinstall, no extension — and shows what
            they still hold. Files are copied before reading; the browser is never touched.
          </div>
        </div>
        <button className="btn" onClick={() => void scan()} disabled={loading}>
          {loading ? 'Scanning…' : 'Rescan'}
        </button>
      </div>

      {profiles.length > 0 && (
        <div className="screen-header" style={{ marginTop: -4 }}>
          <input
            type="search"
            placeholder="Filter files by name, kind or profile…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            aria-label="Filter recoverable files"
            spellCheck={false}
          />
          <button
            className={`chip ${kindFilter === 'all' ? 'active' : ''}`}
            onClick={() => setKindFilter('all')}
          >
            All files
          </button>
          <button
            className={`chip ${kindFilter === 'session' ? 'active' : ''}`}
            onClick={() => setKindFilter('session')}
          >
            Session files
          </button>
          <button
            className={`chip ${kindFilter === 'history' ? 'active' : ''}`}
            onClick={() => setKindFilter('history')}
          >
            History files
          </button>
          <span className="muted" style={{ marginLeft: 'auto', fontSize: 11.5 }}>
            Showing {totalFiles.toLocaleString()} file{totalFiles === 1 ? '' : 's'}
          </span>
          {visiblePaths.length > 0 && (
            <button
              className="btn small"
              disabled={busyFile !== null}
              title="Select every file currently visible"
              onClick={selectVisible}
            >
              Select all visible
            </button>
          )}
          {selected.size > 0 && (
            <>
              <button
                className="btn small primary"
                disabled={busyFile !== null}
                title="Import all selected files one after another"
                onClick={() => void importSelected()}
              >
                Import selected ({selected.size})
              </button>
              <button
                className="btn small"
                disabled={busyFile !== null}
                onClick={clearSelection}
              >
                Clear selection
              </button>
            </>
          )}
          {(filter || kindFilter !== 'all') && (
            <button
              className="btn small"
              title="Reset the Recover filters"
              onClick={clearFilters}
            >
              Reset view
            </button>
          )}
        </div>
      )}

      {profiles.length === 0 && !loading ? (
        <div className="empty">
          <h3>No browser profiles found</h3>
          <p>TabVault looks in the standard Windows locations for Chrome, Edge and Firefox profiles.</p>
        </div>
      ) : (
        <div className="list" style={{ padding: 14, overflow: 'auto' }}>
          {batchProgress && (
            <div className="card" style={{ marginBottom: 14, padding: '10px 14px' }}>
              <span className="badge source">Batch import</span>{' '}
              Importing {batchProgress.current} of {batchProgress.total}: <b>{batchProgress.file}</b>
            </div>
          )}
          {profiles.length > 0 && filteredProfiles.length === 0 && !loading && (
            <div className="empty">
              <h3>No files match this filter</h3>
              <p>
                Try a different word or switch back to All files.{' '}
                <button
                  className="btn small"
                  onClick={clearFilters}
                >
                  Clear filters
                </button>
              </p>
            </div>
          )}
          {filteredProfiles.map(({ profile, files }) => {
            const shownSessions = files.filter((f) => !isHistoryKind(f.kind));
            const shownHistory = files.filter((f) => isHistoryKind(f.kind));
            return (
            <section key={`${profile.browser}-${profile.path}`} className="card" style={{ marginBottom: 14 }}>
              <h2 style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                <span className="badge source">{profile.browser}</span>
                <span>{profile.displayName ?? profile.profileDir}</span>
                <span className="muted" style={{ textTransform: 'none', letterSpacing: 0, marginLeft: 'auto', fontSize: 11 }}>
                  {files.length} file{files.length === 1 ? '' : 's'}
                </span>
                <button
                  className="btn small"
                  title="Open this profile's folder in File Explorer"
                  onClick={() =>
                    void api.openFolder(profile.path)
                      .catch((e) => notify(`Could not open folder: ${String(e)}`))
                  }
                >
                  Open folder
                </button>
              </h2>

              <div className="muted" style={{ fontSize: 11, marginBottom: 10, wordBreak: 'break-all' }}>{profile.path}</div>

              {shownSessions.length > 0 && (
                <>
                  <div className="muted" style={{ fontSize: 11, marginBottom: 6, textTransform: 'uppercase', letterSpacing: '0.06em' }}>Session files</div>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 12 }}>
                    {shownSessions.map((file) => (
                      <div key={file.path} className="row" style={{ padding: '8px 12px', minHeight: 0, border: '1px solid var(--border)', borderRadius: 8 }}>
                        <input
                          type="checkbox"
                          checked={selected.has(file.path)}
                          disabled={file.encrypted || busyFile !== null}
                          onChange={() => toggleSelected(file.path)}
                          aria-label={`Select ${file.name} for batch import`}
                          title={file.encrypted ? 'Encrypted files cannot be batch imported; pick the Sessions/ mirror' : 'Select for batch import'}
                        />
                        <div className="row-text" style={{ flex: 1 }}>
                          <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }}>{file.name}</div>
                          <div className="row-meta">
                            <span>{kindLabel(file.kind)}</span>
                            <span>{fmtBytes(file.sizeBytes)}</span>
                            {file.modifiedMs && <span>{fmtDateTime(file.modifiedMs)}</span>}
                            {file.encrypted && <span className="badge low" title="Chrome/Edge's App-Bound Encryption (v20) cannot be read outside the browser. Import the cleartext Sessions/ mirror instead.">App-Bound encrypted — pick Sessions/ mirror</span>}
                          </div>
                        </div>
                        <button
                          className="btn small primary"
                          disabled={file.encrypted || busyFile !== null}
                          onClick={() => void importFile(file, profile.browser, profile.profileDir)}
                          title={file.encrypted ? 'This file is App-Bound Encrypted; pick the cleartext Sessions/ mirror instead.' : 'Import this file into TabVault'}
                        >
                          {busyFile === file.path ? 'Importing…' : 'Import'}
                        </button>
                      </div>
                    ))}
                  </div>
                </>
              )}

              {shownHistory.length > 0 && (
                <>
                  <div className="muted" style={{ fontSize: 11, marginBottom: 6, textTransform: 'uppercase', letterSpacing: '0.06em' }}>History (seeds visit stats, not open tabs)</div>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                    {shownHistory.map((file) => (
                      <div key={file.path} className="row" style={{ padding: '8px 12px', minHeight: 0, border: '1px solid var(--border)', borderRadius: 8 }}>
                        <input
                          type="checkbox"
                          checked={selected.has(file.path)}
                          disabled={busyFile !== null}
                          onChange={() => toggleSelected(file.path)}
                          aria-label={`Select ${file.name} for batch import`}
                          title="Select for batch import"
                        />
                        <div className="row-text" style={{ flex: 1 }}>
                          <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }}>{file.name}</div>
                          <div className="row-meta">
                            <span>{kindLabel(file.kind)}</span>
                            <span>{fmtBytes(file.sizeBytes)}</span>
                            {file.modifiedMs && <span>{fmtDateTime(file.modifiedMs)}</span>}
                          </div>
                        </div>
                        <button
                          className="btn small"
                          disabled={busyFile !== null}
                          onClick={() => void importFile(file, profile.browser, profile.profileDir)}
                        >
                          {busyFile === file.path ? 'Seeding…' : 'Seed stats'}
                        </button>
                      </div>
                    ))}
                  </div>
                </>
              )}
            </section>
            );
          })}

          {imported.length > 0 && (
            <div className="card">
              <h2>Import results</h2>
              {imported.map((outcome, i) => (
                <div key={i} className="row" style={{ minHeight: 0, padding: '6px 4px' }}>
                  <div className="row-text" style={{ flex: 1 }}>
                    <span style={{ fontFamily: 'Consolas, monospace' }}>{outcome.file}</span>
                    <span className="muted"> — {outcome.itemsImported} imported of {outcome.itemsFound} found</span>
                    {outcome.pinnedImported > 0 && (
                      <span className="badge pin" title="These pinned tabs were imported with their pin state and are restorable as pinned">
                        📌 {outcome.pinnedImported} pinned
                      </span>
                    )}
                  </div>
                  <span className="badge source">{outcome.itemsImported === 0 ? 'already imported' : 'done'}</span>
                </div>
              ))}
              <p className="muted" style={{ marginBottom: 0 }}>Imported tabs appear in <b>Recently Closed</b> with a source badge.
                Files are filtered to skip this browser's unusable entries.</p>
            </div>
          )}

          {importFailures.length > 0 && (
            <div className="card">
              <h2>Import failures</h2>
              {importFailures.map((failure, i) => (
                <div key={i} className="row" style={{ minHeight: 0, padding: '6px 4px' }}>
                  <div className="row-text" style={{ flex: 1 }}>
                    <span style={{ fontFamily: 'Consolas, monospace' }}>{failure.file}</span>
                    <span className="muted"> — {failure.error}</span>
                  </div>
                  <span className="badge low">failed</span>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
