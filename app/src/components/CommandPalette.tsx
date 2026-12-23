// Command palette (Ctrl+Shift+P): screens and quick actions in one searchable
// list, with keyboard navigation and the shared dialog focus trap.

import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { Screen } from './Sidebar';
import { useFocusTrap } from './Shared';

interface Command {
  id: string;
  group: 'Screens' | 'Actions';
  label: string;
  description: string;
  keywords: string;
  run: () => void;
}

function fmtRetention(result: Record<string, number>): string {
  const entries = Object.entries(result);
  return entries.length === 0
    ? 'nothing to prune'
    : entries.map(([key, value]) => `${value} ${key}`).join(', ');
}

export default function CommandPalette({
  open,
  onClose,
  onNavigate,
  onPausedChange,
  notify,
}: {
  open: boolean;
  onClose: () => void;
  onNavigate: (screen: Screen) => void;
  onPausedChange: (paused: boolean) => void;
  notify: (msg: string) => void;
}) {
  const [query, setQuery] = useState('');
  const [index, setIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  useFocusTrap(open, boxRef, onClose);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setIndex(0);
    requestAnimationFrame(() => inputRef.current?.focus());
  }, [open]);

  useEffect(() => {
    setIndex(0);
  }, [query]);

  if (!open) return null;

  const commands: Command[] = [
    {
      id: 'screen-overview',
      group: 'Screens',
      label: 'Go to Overview',
      description: 'Local dashboard, setup checklist and quick actions',
      keywords: 'home dashboard overview',
      run: () => onNavigate('overview'),
    },
    {
      id: 'screen-recently',
      group: 'Screens',
      label: 'Go to Recently Closed',
      description: 'Search, filter and restore closed tabs and windows',
      keywords: 'closed tabs history restore',
      run: () => onNavigate('recently'),
    },
    {
      id: 'screen-timeline',
      group: 'Screens',
      label: 'Go to Timeline',
      description: 'Browse snapshots and compare two moments',
      keywords: 'snapshots timeline history compare',
      run: () => onNavigate('timeline'),
    },
    {
      id: 'screen-pinned',
      group: 'Screens',
      label: 'Go to Pinned Vault',
      description: 'Every site ever pinned, with restore options',
      keywords: 'pinned pins vault restore',
      run: () => onNavigate('pinned'),
    },
    {
      id: 'screen-mostused',
      group: 'Screens',
      label: 'Go to Most Used',
      description: 'Top sites by visits or active time, plus activity chart',
      keywords: 'stats statistics top sites activity chart',
      run: () => onNavigate('mostused'),
    },
    {
      id: 'screen-recover',
      group: 'Screens',
      label: 'Go to Recover from the past',
      description: 'Detect and import browser session or history files',
      keywords: 'recover import browser profiles sessions history',
      run: () => onNavigate('recover'),
    },
    {
      id: 'screen-settings',
      group: 'Screens',
      label: 'Go to Settings',
      description: 'Capture, retention, backups, encryption, diagnostics',
      keywords: 'settings preferences backup encryption diagnostics',
      run: () => onNavigate('settings'),
    },
    {
      id: 'action-snapshot',
      group: 'Actions',
      label: 'Take snapshot',
      description: 'Ask the extension to capture the current tabs on its next poll',
      keywords: 'snapshot capture now save tabs',
      run: () => {
        void api.snapshotNow()
          .then((jobId) => notify(`Snapshot requested (job #${jobId}). The extension captures on its next poll.`))
          .catch((e) => notify(`Could not request a snapshot: ${String(e)}`));
      },
    },
    {
      id: 'action-backup',
      group: 'Actions',
      label: 'Back up vault now',
      description: 'Write a consistent timestamped copy of the database into backups/',
      keywords: 'backup save vault copy',
      run: () => {
        void api.backupNow()
          .then((path) => notify(`Backup written to ${path}`))
          .catch((e) => notify(`Backup failed: ${String(e)}`));
      },
    },
    {
      id: 'action-pause',
      group: 'Actions',
      label: 'Pause or resume recording',
      description: 'Toggle capture across the extension and app',
      keywords: 'pause resume recording stop start capture',
      run: () => {
        void api.pauseToggle()
          .then((paused) => {
            onPausedChange(paused);
            notify(paused ? 'Recording paused.' : 'Recording resumed.');
          })
          .catch((e) => notify(`Could not toggle recording: ${String(e)}`));
      },
    },
    {
      id: 'action-retention',
      group: 'Actions',
      label: 'Run retention pruning now',
      description: 'Apply the current retention tiers immediately',
      keywords: 'retention prune cleanup delete snapshots',
      run: () => {
        void api.retentionRun()
          .then((result) => notify(`Pruned: ${fmtRetention(result)}.`))
          .catch((e) => notify(`Prune failed: ${String(e)}`));
      },
    },
    {
      id: 'action-export-json',
      group: 'Actions',
      label: 'Export history as JSON',
      description: 'Write machine-readable history into exports/',
      keywords: 'export history json save',
      run: () => {
        void api.exportJson()
          .then((path) => notify(`Exported to ${path}`))
          .catch((e) => notify(`Export failed: ${String(e)}`));
      },
    },
    {
      id: 'action-export-html',
      group: 'Actions',
      label: 'Export history as HTML bookmarks',
      description: 'Write a bookmarks-style HTML file into exports/',
      keywords: 'export history html bookmarks save',
      run: () => {
        void api.exportHtml()
          .then((path) => notify(`Exported to ${path}`))
          .catch((e) => notify(`Export failed: ${String(e)}`));
      },
    },
    {
      id: 'action-export-snapshot',
      group: 'Actions',
      label: 'Export latest snapshot tabs as CSV',
      description: 'Write the newest snapshot metadata and captured tabs into exports/',
      keywords: 'export snapshot csv tabs latest',
      run: () => {
        void api.timeline(undefined, undefined, undefined, 1, 0)
          .then((rows) => {
            if (!rows[0]) throw new Error('no snapshots recorded yet');
            return api.exportSnapshotCsv(rows[0].id);
          })
          .then((path) => notify(`Snapshot tabs CSV written to ${path}`))
          .catch((e) => notify(`Snapshot export failed: ${String(e)}`));
      },
    },
    {
      id: 'action-export-pinned',
      group: 'Actions',
      label: 'Export pinned-site history as CSV',
      description: 'Write every pinned site and its pin history into exports/',
      keywords: 'export pinned vault csv sites history',
      run: () => {
        void api
          .exportPinnedCsv()
          .then((path) => notify(`Pinned-site history CSV written to ${path}`))
          .catch((e) => notify(`Pinned CSV export failed: ${String(e)}`));
      },
    },
    {
      id: 'action-open-exports',
      group: 'Actions',
      label: 'Open exports folder',
      description: 'Open the folder with reports, CSV and settings exports',
      keywords: 'open exports folder files',
      run: () => {
        void api.exportOpenFolder().catch((e) => notify(`Could not open exports folder: ${String(e)}`));
      },
    },
    {
      id: 'action-open-data',
      group: 'Actions',
      label: 'Open data folder',
      description: 'Open %APPDATA%\\TabVault in File Explorer',
      keywords: 'open data folder appdata vault',
      run: () => {
        void api.openDataFolder().catch((e) => notify(`Could not open data folder: ${String(e)}`));
      },
    },
  ];

  const q = query.trim().toLowerCase();
  const shown = q
    ? commands.filter((command) =>
        `${command.label} ${command.description} ${command.keywords}`.toLowerCase().includes(q),
      )
    : commands;

  const runCommand = (command: Command) => {
    onClose();
    command.run();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setIndex((i) => Math.min(Math.max(0, shown.length - 1), i + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setIndex((i) => Math.max(0, i - 1));
    } else if (e.key === 'Enter' && shown[index]) {
      e.preventDefault();
      runCommand(shown[index]);
    }
  };

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-label="Command palette" onClick={onClose}>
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
          placeholder="Type a screen or action…  (Esc to close)"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          aria-label="Command palette"
          autoComplete="off"
          spellCheck={false}
        />
        <div className="search-results" role="listbox" aria-label="Commands">
          {shown.length === 0 && (
            <div className="empty" style={{ padding: 26 }}>
              <p>No screen or action matches “{query.trim()}”.</p>
            </div>
          )}
          {shown.map((command, i) => (
            <button
              key={command.id}
              type="button"
              role="option"
              aria-selected={i === index}
              className="row"
              style={{
                width: '100%',
                border: 'none',
                borderRadius: 0,
                background: i === index ? 'var(--accent-soft)' : undefined,
                textAlign: 'left',
              }}
              onMouseEnter={() => setIndex(i)}
              onClick={() => runCommand(command)}
            >
              <div className="row-text">
                <div className="row-title">{command.label}</div>
                <div className="row-meta">
                  <span className="badge source">{command.group}</span>
                  <span>{command.description}</span>
                </div>
              </div>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
