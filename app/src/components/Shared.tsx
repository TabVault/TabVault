// Shared bits for the screens: formatting + favicon + badges.

import { useEffect, useRef, useState } from 'react';

export function fmtAge(ms: number | null | undefined): string {
  if (!ms) return '—';
  const diff = Date.now() - ms;
  const abs = Math.abs(diff);
  if (abs < 60_000) return 'just now';
  if (abs < 3600_000) return `${Math.floor(abs / 60_000)}m ago`;
  if (abs < 86_400_000) return `${Math.floor(abs / 3600_000)}h ago`;
  const days = Math.floor(abs / 86_400_000);
  if (days < 30) return days === 1 ? 'yesterday' : `${days}d ago`;
  return new Date(ms).toLocaleDateString();
}

export function fmtDateTime(ms: number | null | undefined): string {
  if (!ms) return '—';
  return new Date(ms).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function fmtDate(ms: number | null | undefined): string {
  if (!ms) return '—';
  return new Date(ms).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

export function fmtMs(ms: number | null | undefined): string {
  if (!ms) return '0s';
  const sec = Math.floor(ms / 1000);
  if (sec < 60) return `${sec}s`;
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m`;
  const hours = Math.floor(min / 60);
  return `${hours}h ${min % 60}m`;
}

export function sourceLabel(source: string): string {
  switch (source) {
    case 'extension': return 'Live capture';
    case 'chromium_snss': return 'Chrome/Edge file';
    case 'firefox_sessionstore': return 'Firefox file';
    case 'firefox_places': return 'Firefox history';
    case 'chromium_history': return 'Chrome/Edge history';
    case 'browser_sessions': return 'Browser sessions';
    case 'browser_history': return 'Browser history';
    case 'seed_json': return 'Seed JSON';
    case 'import': return 'Imported';
    default: return source;
  }
}

export function confidenceBadge(c: string): string | null {
  if (c === 'low') return 'low confidence';
  if (c === 'medium') return null;
  return null;
}

export function Favicon({ url, title }: { url: string; title: string }) {
  const [broken, setBroken] = useState(false);
  let letter = '?';
  try {
    letter = new URL(url).hostname.replace(/^www\./, '').charAt(0).toUpperCase() || '?';
  } catch {
    letter = (title || '?').charAt(0).toUpperCase();
  }
  if (broken) {
    return <span className="favicon">{letter}</span>;
  }
  const favicon = (() => {
    try {
      return `${new URL(url).origin}/favicon.ico`;
    } catch {
      return null;
    }
  })();
  if (!favicon) return <span className="favicon">{letter}</span>;
  return (
    <span className="favicon">
      <img src={favicon} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setBroken(true)} />
    </span>
  );
}

export function groupColor(color: string | null | undefined): string {
  switch (color) {
    case 'blue': return '#64b5f6';
    case 'red': return '#e57373';
    case 'yellow': return '#ffd54f';
    case 'green': return '#81c784';
    case 'pink': return '#f48fb1';
    case 'purple': return '#ba68c8';
    case 'cyan': return '#80deea';
    case 'orange': return '#ffb74d';
    default: return '#9e9e9e';
  }
}

// Copies text to the clipboard, falling back to a hidden textarea when the
// async clipboard API is unavailable in the webview.
export async function copyToClipboard(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return;
    }
  } catch {
    // fall through to the legacy path
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  const ok = document.execCommand('copy');
  document.body.removeChild(area);
  if (!ok) throw new Error('clipboard is unavailable');
}

// Small, safe localStorage helpers for UI preferences (never vault data).
export function loadStored<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function storeValue(key: string, value: unknown): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // localStorage can be unavailable; preferences simply do not persist.
  }
}

// Traps Tab focus inside a dialog while active and restores focus to the
// element that opened it when the dialog closes.
export function useFocusTrap<T extends HTMLElement>(
  active: boolean,
  ref: { current: T | null },
  onEscape?: () => void,
): void {
  const escapeRef = useRef(onEscape);
  escapeRef.current = onEscape;

  useEffect(() => {
    if (!active) return undefined;
    const node = ref.current;
    const previous = document.activeElement as HTMLElement | null;
    const focusable = () =>
      node
        ? Array.from(
            node.querySelectorAll<HTMLElement>(
              'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
            ),
          )
        : [];
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        escapeRef.current?.();
        return;
      }
      if (event.key !== 'Tab') return;
      const items = focusable();
      if (items.length === 0) {
        event.preventDefault();
        node?.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const current = document.activeElement as HTMLElement | null;
      if (event.shiftKey) {
        if (!node || current === first || !node.contains(current)) {
          event.preventDefault();
          last.focus();
        }
      } else if (!node || current === last || !node.contains(current)) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKeyDown);
    const raf = window.requestAnimationFrame(() => {
      if (!node) return;
      if (!node.contains(document.activeElement)) {
        const items = focusable();
        (items[0] ?? node).focus();
      }
    });
    return () => {
      window.cancelAnimationFrame(raf);
      document.removeEventListener('keydown', onKeyDown);
      if (previous && previous.isConnected) previous.focus();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, ref]);
}
