// Global search overlay: Ctrl+K everywhere, results from the FTS index.

import { useEffect, useRef, useState } from 'react';
import { api, type SearchHit } from '../api';
import { Favicon, fmtAge, loadStored, storeValue } from './Shared';

const RECENTS_KEY = 'tabvault.recentSearches';

export default function GlobalSearch({ open, onClose, notify }: { open: boolean; onClose: () => void; notify: (msg: string) => void }) {
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [index, setIndex] = useState(0);
  const [kindFilter, setKindFilter] = useState<'all' | 'pinned' | 'closed' | 'visited'>('all');
  const [recents, setRecents] = useState<string[]>(() => {
    const stored = loadStored<string[]>(RECENTS_KEY, []);
    return Array.isArray(stored)
      ? stored.filter((item) => typeof item === 'string' && item.trim().length > 0).slice(0, 8)
      : [];
  });
  const inputRef = useRef<HTMLInputElement>(null);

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
    } else if (e.key === 'Escape') {
      onClose();
    }
  };

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-label="Global search" onClick={onClose}>
      <div className="search-box" onClick={(e) => e.stopPropagation()}>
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
              {!query.trim() && recents.length > 0 ? (
                <>
                  <p>Type to search everything you have ever visited.</p>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', justifyContent: 'center' }}>
                    {recents.map((item) => (
                      <button key={item} className="chip" onClick={() => setQuery(item)}>
                        {item}
                      </button>
                    ))}
                  </div>
                  <button className="btn small" onClick={clearRecents}>Clear recent searches</button>
                </>
              ) : (
                <p>
                  {query.trim()
                    ? kindFilter === 'all'
                      ? 'No matches. (Search matches titles, domains and URL words.)'
                      : 'No matches with this filter — try All.'
                    : 'Type to search everything you have ever visited.'}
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
