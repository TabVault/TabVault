// Global search overlay: Ctrl+K everywhere, results from the FTS index.

import { useEffect, useRef, useState } from 'react';
import { api, type SearchHit } from '../api';
import { Favicon, fmtAge, loadStored, storeValue, useFocusTrap } from './Shared';

const RECENTS_KEY = 'tabvault.recentSearches';
const SAVED_KEY = 'tabvault.savedSearches';

type SearchKind = 'all' | 'pinned' | 'closed' | 'visited';

interface SavedSearch {
  name: string;
  query: string;
  kind: SearchKind;
}

function loadSavedSearches(): SavedSearch[] {
  const stored = loadStored<unknown>(SAVED_KEY, []);
  if (!Array.isArray(stored)) return [];
  const out: SavedSearch[] = [];
  for (const item of stored) {
    if (typeof item !== 'object' || item === null) continue;
    const rec = item as Record<string, unknown>;
    const name = typeof rec.name === 'string' ? rec.name.trim() : '';
    const query = typeof rec.query === 'string' ? rec.query.trim() : '';
    if (!name || !query) continue;
    const kind: SearchKind =
      rec.kind === 'pinned' ? 'pinned' :
      rec.kind === 'closed' ? 'closed' :
      rec.kind === 'visited' ? 'visited' : 'all';
    out.push({ name: name.slice(0, 60), query: query.slice(0, 300), kind });
    if (out.length >= 20) break;
  }
  return out;
}

export default function GlobalSearch({ open, onClose, notify }: { open: boolean; onClose: () => void; notify: (msg: string) => void }) {
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [index, setIndex] = useState(0);
  const [kindFilter, setKindFilter] = useState<SearchKind>('all');
  const [recents, setRecents] = useState<string[]>(() => {
    const stored = loadStored<string[]>(RECENTS_KEY, []);
    return Array.isArray(stored)
      ? stored.filter((item) => typeof item === 'string' && item.trim().length > 0).slice(0, 8)
      : [];
  });
  const [saved, setSaved] = useState<SavedSearch[]>(loadSavedSearches);
  const inputRef = useRef<HTMLInputElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  useFocusTrap(open, boxRef, onClose);

  const rememberQuery = (value: string) => {
    const trimmed = value.trim();
    if (trimmed.length < 2) return;
    setRecents((prev) => {
      const next = [trimmed, ...prev.filter((item) => item.toLowerCase() !== trimmed.toLowerCase())].slice(0, 8);
      storeValue(RECENTS_KEY, next);
      return next;
    });
  };

  const clearRecents = () => {
    setRecents([]);
    storeValue(RECENTS_KEY, []);
  };

  const persistSaved = (next: SavedSearch[]) => {
    setSaved(next);
    storeValue(SAVED_KEY, next);
  };

  const saveCurrentSearch = () => {
    const q = query.trim();
    if (!q) return;
    const name = window.prompt('Name this saved search:', q.slice(0, 40))?.trim();
    if (!name) return;
    const entry: SavedSearch = { name: name.slice(0, 60), query: q.slice(0, 300), kind: kindFilter };
    const next = [
      entry,
      ...saved.filter((item) => item.name.toLowerCase() !== entry.name.toLowerCase()),
    ].slice(0, 20);
    persistSaved(next);
    notify(`Saved search “${entry.name}”.`);
  };

  const renameSavedSearch = (item: SavedSearch) => {
    const name = window.prompt('Rename saved search:', item.name)?.trim();
    if (!name || name === item.name) return;
    const next = saved.map((entry) =>
      entry.name === item.name && entry.query === item.query
        ? { ...entry, name: name.slice(0, 60) }
        : entry,
    );
    persistSaved(next);
    notify('Saved search renamed.');
  };

  const deleteSavedSearch = (item: SavedSearch) => {
    persistSaved(saved.filter((entry) => !(entry.name === item.name && entry.query === item.query)));
    notify('Saved search deleted.');
  };

  useEffect(() => {
    if (open) {
      setQuery('');
      setHits([]);
      setIndex(0);
      setKindFilter('all');
      // Focus after the overlay mounts.
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => {
      const q = query.trim();
      if (!q) {
        setHits([]);
        return;
      }
      void api.globalSearch(q, 150).then((rows) => {
        setHits(rows);
        setIndex(0);
      }).catch(() => setHits([]));
    }, 120);
    return () => clearTimeout(t);
  }, [query, open]);

  useEffect(() => {
    setIndex(0);
  }, [kindFilter]);

  const shownHits = kindFilter === 'all'
    ? hits
    : hits.filter((hit) => {
        if (kindFilter === 'pinned') return hit.pinned;
        return hit.kind === kindFilter;
      });

  if (!open) return null;

  const activate = (hit: SearchHit) => {
    rememberQuery(query);
    void api.openUrl(hit.url);
    notify(`Opening ${hit.domain}…`);
    onClose();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setIndex((i) => Math.min(Math.max(0, shownHits.length - 1), i + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setIndex((i) => Math.max(0, i - 1));
    } else if (e.key === 'Enter' && shownHits[index]) {
      e.preventDefault();
      activate(shownHits[index]);
    } else if (e.key === 'Enter' && query.trim()) {
      rememberQuery(query);
    }
  };

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-label="Global search" onClick={onClose}>
      <div
        ref={boxRef}
        tabIndex={-1}
        className="search-box"
        style={{ outline: 'none' }}
        onClick={(e) => e.stopPropagation()}
      >
        <input
          ref={inputRef}
          type="text"
          placeholder="Search your entire browser history…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          aria-label="Global search"
          autoComplete="off"
          spellCheck={false}
        />
        {query.trim() && (
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', padding: '8px 14px', borderBottom: '1px solid var(--border)' }}>
            <span className="muted" style={{ fontSize: 11.5, flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              Searching “{query.trim()}”{kindFilter !== 'all' ? ` · ${kindFilter} only` : ''}
            </span>
            <button
              className="btn small"
              title="Save this query and filter under a name"
              onClick={saveCurrentSearch}
            >
              Save search…
            </button>
          </div>
        )}
        <div className="search-results" role="listbox">
          {hits.length > 0 && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: '8px 14px', borderBottom: '1px solid var(--border)' }}>
              {([
                ['all', 'All'],
                ['pinned', 'Pinned'],
                ['closed', 'Closed tabs'],
                ['visited', 'Visited'],
              ] as const).map(([key, label]) => (
                <button
                  key={key}
                  className={`chip ${kindFilter === key ? 'active' : ''}`}
                  aria-pressed={kindFilter === key}
                  onClick={() => setKindFilter(key)}
                >
                  {label}
                </button>
              ))}
              <span className="muted" style={{ marginLeft: 'auto', fontSize: 11, alignSelf: 'center' }}>
                {shownHits.length} of {hits.length}
              </span>
            </div>
          )}
          {shownHits.length === 0 && (
            <div className="empty" style={{ padding: 30 }}>
              {!query.trim() ? (
                <>
                  <p>Type to search everything you have ever visited.</p>
                  {saved.length > 0 && (
                    <div style={{ width: '100%', maxWidth: 560 }}>
                      <div className="muted" style={{ fontSize: 11, textTransform: 'uppercase', letterSpacing: '0.06em', marginBottom: 6 }}>
                        Saved searches
                      </div>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                        {saved.map((item) => (
                          <div
                            key={`${item.name}:${item.query}`}
                            style={{ display: 'flex', gap: 6, alignItems: 'center', justifyContent: 'center', flexWrap: 'wrap' }}
                          >
                            <button
                              className="chip"
                              title={`Search “${item.query}”${item.kind !== 'all' ? ` (${item.kind})` : ''}`}
                              onClick={() => {
                                setQuery(item.query);
                                setKindFilter(item.kind);
                              }}
                            >
                              {item.name}
                            </button>
                            <button className="btn small" onClick={() => renameSavedSearch(item)}>Rename</button>
                            <button className="btn small" onClick={() => deleteSavedSearch(item)}>Delete</button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                  {recents.length > 0 && (
                    <>
                      <div className="muted" style={{ fontSize: 11, textTransform: 'uppercase', letterSpacing: '0.06em', marginTop: 8 }}>
                        Recent searches
                      </div>
                      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', justifyContent: 'center' }}>
                        {recents.map((item) => (
                          <button key={item} className="chip" onClick={() => setQuery(item)}>
                            {item}
                          </button>
                        ))}
                      </div>
                      <button className="btn small" onClick={clearRecents}>Clear recent searches</button>
                    </>
                  )}
                </>
              ) : (
                <p>
                  {kindFilter === 'all'
                    ? 'No matches. (Search matches titles, domains and URL words.)'
                    : 'No matches with this filter — try All.'}
                </p>
              )}
            </div>
          )}
          {shownHits.map((hit, i) => (
            <button
              key={`${hit.url}-${i}`}
              role="option"
              aria-selected={i === index}
              className="row"
              style={{ width: '100%', border: 'none', borderRadius: 0, background: i === index ? 'var(--accent-soft)' : undefined, textAlign: 'left' }}
              onMouseEnter={() => setIndex(i)}
              onClick={() => activate(hit)}
            >
              <Favicon url={hit.url} title={hit.title} />
              <div className="row-text">
                <div className="row-title">{hit.title || hit.domain}</div>
                <div className="row-meta">
                  <span className="domain">{hit.domain}</span>
                  <span className="badge">{hit.kind}</span>
                  {hit.pinned && <span className="badge pin">pinned</span>}
                  <span>{hit.visitCount.toLocaleString()} visits · {fmtAge(hit.lastSeenMs)}</span>
                </div>
              </div>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
