// Keyboard shortcut reference (press ? or open from the sidebar).

import { useRef } from 'react';
import { useFocusTrap } from './Shared';

const GROUPS: { title: string; items: [string, string][] }[] = [
  {
    title: 'Anywhere',
    items: [
      ['Ctrl + K', 'Search everything you have ever visited'],
      ['Ctrl + Shift + P', 'Open the command palette for screens and quick actions'],
      ['Ctrl + Alt + R', 'Restore the last closed window'],
      ['?', 'Show this shortcut reference'],
      ['Alt + 1…6', 'Go to Recently Closed, Timeline, Pinned Vault, Most Used, Recover, Settings'],
    ],
  },
  {
    title: 'Recently Closed',
    items: [
      ['Ctrl + F', 'Jump to the search box'],
      ['↑ / ↓', 'Move through the rows'],
      ['Space', 'Select or clear the focused row'],
      ['Enter', 'Restore the focused tab'],
      ['Esc', 'Clear the selection'],
    ],
  },
  {
    title: 'Timeline',
    items: [
      ['/', 'Jump to the snapshot search box'],
      ['↑ / ↓', 'Move through snapshots'],
      ['Home / End', 'Jump to the first or last snapshot'],
      ['Enter', 'Restore the selected snapshot'],
    ],
  },
  {
    title: 'Global search',
    items: [
      ['↑ / ↓', 'Move through the results'],
      ['Enter', 'Open the selected result in your browser'],
      ['Esc', 'Close search'],
    ],
  },
];

export default function ShortcutsHelp({ open, onClose }: { open: boolean; onClose: () => void }) {
  const panelRef = useRef<HTMLDivElement>(null);
  useFocusTrap(open, panelRef, onClose);
  if (!open) return null;
  return (
    <div
      className="overlay"
      role="dialog"
      aria-modal="true"
      aria-label="Keyboard shortcuts"
      onClick={onClose}
    >
      <div
        ref={panelRef}
        tabIndex={-1}
        className="compare-panel"
        style={{ width: 'min(640px, 94vw)', maxHeight: '80vh', outline: 'none' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="compare-head">
          <div>
            <h2>Keyboard shortcuts</h2>
            <div className="screen-sub">Everything works without a mouse except restoring tabs.</div>
          </div>
          <button className="btn small" onClick={onClose}>Close</button>
        </div>
        <div style={{ overflowY: 'auto', padding: '6px 18px 16px' }}>
          {GROUPS.map((group) => (
            <section key={group.title} style={{ marginTop: 12 }}>
              <div
                className="muted"
                style={{ fontSize: 11, textTransform: 'uppercase', letterSpacing: '0.06em', marginBottom: 6 }}
              >
                {group.title}
              </div>
              {group.items.map(([keys, action]) => (
                <div
                  key={keys}
                  className="form-row"
                  style={{ padding: '7px 0', justifyContent: 'flex-start', gap: 14 }}
                >
                  <span className="kbd" style={{ minWidth: 96, textAlign: 'center' }}>{keys}</span>
                  <span style={{ fontSize: 13 }}>{action}</span>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
