// Overview: a compact local dashboard with today's counts, backup health,
// recent restore/import activity, restore requests and quick actions.

import { useCallback, useEffect, useState } from 'react';
import {
  api,
  type AuditEntry,
  type BackupInfo,
  type OverviewStats,
} from '../api';
import { fmtAge, fmtDateTime, loadStored, storeValue } from './Shared';
import type { Screen } from './Sidebar';

const CHECKLIST_KEY = 'tabvault.overview.checklistDismissed';

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function actionLabel(action: string): string {
  switch (action) {
    case 'restore_backup': return 'Restore backup';
    case 'undo_restore': return 'Undo last restore';
    case 'portable_import': return 'Import portable bundle';
    case 'portable_import_plaintext': return 'Import portable bundle as plaintext';
    default: return action;
  }
}

function requestLabel(action: string): string {
  switch (action) {
    case 'open_window': return 'Open tabs';
    case 'repin_all': return 'Re-pin pinned tabs';
    case 'capture_now': return 'Take snapshot';
    default: return action;
  }
}

export default function Overview({
  notify,
  onNavigate,
}: {
  notify: (msg: string) => void;
  onNavigate: (screen: Screen) => void;
}) {
  const [overview, setOverview] = useState<OverviewStats | null>(null);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [audit, setAudit] = useState<AuditEntry[]>([]);
  const [requests, setRequests] = useState<[number, string, string, string, number | null][]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<'snapshot' | 'backup' | null>(null);
  const [checklistDismissed, setChecklistDismissed] = useState<boolean>(() =>
    loadStored<boolean>(CHECKLIST_KEY, false) === true,
  );

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [ov, backupList, auditList, requestList] = await Promise.all([
        api.overview(),
        api.listBackups().catch(() => [] as BackupInfo[]),
        api.auditLog().catch(() => [] as AuditEntry[]),
        api.recentRestoreRequests().catch(() => [] as [number, string, string, string, number | null][]),
      ]);
      setOverview(ov);
      setBackups(backupList);
      setAudit(auditList);
      setRequests(requestList);
    } catch (e) {
      notify(`Could not load overview: ${String(e)}`);
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);

  const takeSnapshot = () => {
    if (busy !== null) return;
    setBusy('snapshot');
    void api.snapshotNow()
      .then((jobId) => {
        notify(`Snapshot requested (job #${jobId}). The extension captures on its next poll.`);
        void load();
      })
      .catch((e) => notify(`Could not request a snapshot: ${String(e)}`))
      .finally(() => setBusy(null));
  };

  const backupNow = () => {
    if (busy !== null) return;
    setBusy('backup');
    void api.backupNow()
      .then((path) => {
        notify(`Backup written to ${path}`);
        void load();
      })
      .catch((e) => notify(`Backup failed: ${String(e)}`))
      .finally(() => setBusy(null));
  };

  const latestBackup = backups[0];
  const readableBackups = backups.filter((b) => b.readable).length;
  const recentAudit = (audit.length > 0 ? audit : overview?.auditEntries ?? []).slice(0, 5);
  const recentRequests = requests.slice(0, 5);
  const pendingRestores = overview?.pendingRestores ?? 0;

  const extensionConnected =
    Boolean(overview && overview.lastExtensionSeenMs > 0) &&
    Date.now() - (overview?.lastExtensionSeenMs ?? 0) < 5 * 60_000;
  const hasSnapshot = (overview?.totalSnapshots ?? 0) > 0;
  const hasBackup = backups.length > 0;
  const encryptionOn = Boolean(overview?.encrypted);
  const setupComplete = extensionConnected && hasSnapshot && hasBackup && encryptionOn;
  const checklistSteps = [
    { key: 'extension', label: 'Browser extension connected', done: extensionConnected },
    { key: 'snapshot', label: 'First snapshot recorded', done: hasSnapshot },
    { key: 'backup', label: 'First local backup written', done: hasBackup },
    { key: 'encryption', label: 'Database encryption enabled', done: encryptionOn },
  ];

  const dismissChecklist = () => {
    setChecklistDismissed(true);
    storeValue(CHECKLIST_KEY, true);
  };

  const showChecklist = () => {
    setChecklistDismissed(false);
    storeValue(CHECKLIST_KEY, false);
  };

  const stats = [
    ['Today — snapshots', overview?.todaySnapshots ?? 0],
    ['Today — closed tabs', overview?.todayClosedTabs ?? 0],
    ['Today — closed windows', overview?.todayClosedWindows ?? 0],
    ['Pending restore requests', pendingRestores],
    ['Total snapshots', overview?.totalSnapshots ?? 0],
    ['Total closed tabs', overview?.totalClosedTabs ?? 0],
  ] as [string, number][];

  return (
    <div className="screen">
      <div className="screen-header" style={{ justifyContent: 'space-between' }}>
        <div>
          <h1>Overview</h1>
          <div className="screen-sub">
            A quick local snapshot of your vault — nothing leaves this machine.
            {loading ? ' Loading…' : ''}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', justifyContent: 'flex-end' }}>
          {checklistDismissed && (
            <button className="btn small" onClick={showChecklist} title="Show the first-run setup checklist again">
              Setup checklist
            </button>
          )}
          <button className="btn" onClick={() => void load()} disabled={loading}>
            {loading ? 'Refreshing…' : 'Refresh'}
          </button>
        </div>
      </div>

      <div className="settings-grid">
        {!checklistDismissed && (
          <section className="card">
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
              <h2 style={{ margin: 0 }}>First-run setup checklist</h2>
              <button className="btn small" style={{ marginLeft: 'auto' }} onClick={dismissChecklist}>
                Dismiss
              </button>
            </div>
            <div className="help" style={{ marginBottom: 10 }}>
              {setupComplete
                ? 'Everything is set up. You can dismiss this checklist and it will stay hidden.'
                : 'A few optional steps make TabVault more useful. Each button below starts the missing step; this checklist is stored locally.'}
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {checklistSteps.map((step) => (
                <div
                  key={step.key}
                  className="row"
                  style={{ padding: '8px 10px', minHeight: 0, border: '1px solid var(--border)', borderRadius: 8 }}
                >
                  <span className="badge" style={{ color: step.done ? 'var(--accent)' : 'var(--muted)' }}>
                    {step.done ? 'done' : 'todo'}
                  </span>
                  <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                    <div className="row-title" style={{ fontSize: 12.5 }}>{step.label}</div>
                    {step.key === 'extension' && (
                      <div className="row-meta">
                        {extensionConnected
                          ? <span>Last check-in {fmtAge(overview?.lastExtensionSeenMs)}</span>
                          : (
                            <span>
                              {overview && overview.lastExtensionSeenMs > 0
                                ? `Last check-in ${fmtAge(overview.lastExtensionSeenMs)} — open a browser to reconnect.`
                                : 'Install and register the extension, then open your browser.'}
                            </span>
                          )}
                      </div>
                    )}
                  </div>
                  {!step.done && step.key === 'extension' && (
                    <button className="btn small" disabled={loading} onClick={() => void load()}>Recheck</button>
                  )}
                  {!step.done && step.key === 'snapshot' && (
                    <button className="btn small primary" disabled={busy !== null} onClick={takeSnapshot}>
                      {busy === 'snapshot' ? 'Requesting…' : 'Take snapshot'}
                    </button>
                  )}
                  {!step.done && step.key === 'backup' && (
                    <button className="btn small" disabled={busy !== null} onClick={backupNow}>
                      {busy === 'backup' ? 'Backing up…' : 'Back up now'}
                    </button>
                  )}
                  {!step.done && step.key === 'encryption' && (
                    <button className="btn small" onClick={() => onNavigate('settings')}>Open Settings</button>
                  )}
                </div>
              ))}
            </div>
          </section>
        )}

        <section className="card">
          <h2>Quick actions</h2>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button
              className="btn primary"
              disabled={busy !== null}
              title="Ask the extension to capture the current tabs on its next poll"
              onClick={takeSnapshot}
            >
              {busy === 'snapshot' ? 'Requesting…' : 'Take snapshot'}
            </button>
            <button
              className="btn"
              disabled={busy !== null}
              title="Write a consistent backup copy of the vault"
              onClick={backupNow}
            >
              {busy === 'backup' ? 'Backing up…' : 'Back up now'}
            </button>
            <button className="btn" onClick={() => onNavigate('recover')}>
              Recover from the past
            </button>
            <button className="btn" onClick={() => onNavigate('timeline')}>
              Open Timeline
            </button>
            <button className="btn" onClick={() => onNavigate('recently')}>
              Recently Closed
            </button>
          </div>
          <div className="help" style={{ marginTop: 10 }}>
            “Take snapshot” queues a manual capture request for the browser extension; it does not create a
            backup. Use “Back up now” for the vault file.
          </div>
        </section>

        <section className="card">
          <h2>Today &amp; totals</h2>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 8 }}>
            {stats.map(([label, value]) => (
              <div
                key={label}
                style={{ padding: '10px 12px', border: '1px solid var(--border)', borderRadius: 8, background: 'var(--panel-2)' }}
              >
                <div className="muted" style={{ fontSize: 10.5, textTransform: 'uppercase', letterSpacing: '0.05em' }}>{label}</div>
                <div style={{ fontSize: 18, fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                  {value.toLocaleString()}
                </div>
              </div>
            ))}
          </div>
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Backup health</h2>
            <button className="btn small" style={{ marginLeft: 'auto' }} onClick={() => onNavigate('settings')}>
              Backup settings
            </button>
          </div>
          {!latestBackup ? (
            <div className="muted" style={{ fontSize: 12 }}>
              No local backups yet. Use “Back up now” above or enable daily backups in Settings.
            </div>
          ) : (
            <>
              <div className="row" style={{ minHeight: 0, padding: '6px 4px' }}>
                <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                  <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }}>
                    {latestBackup.name}
                  </div>
                  <div className="row-meta">
                    <span>{fmtAge(latestBackup.modifiedMs)}</span>
                    <span>{fmtBytes(latestBackup.sizeBytes)}</span>
                    {latestBackup.readable ? (
                      <span className="badge source">readable</span>
                    ) : (
                      <span className="badge low">unreadable</span>
                    )}
                  </div>
                </div>
              </div>
              <div className="help" style={{ marginTop: 6 }}>
                {readableBackups} of {backups.length} backup{backups.length === 1 ? '' : 's'} readable.
                Open Settings → Local backups to preview, verify or restore one.
              </div>
            </>
          )}
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Recent restore &amp; import activity</h2>
            <button className="btn small" style={{ marginLeft: 'auto' }} onClick={() => onNavigate('settings')}>
              Open log in Settings
            </button>
          </div>
          {recentAudit.length === 0 ? (
            <div className="muted" style={{ fontSize: 12 }}>No restore or import activity recorded yet.</div>
          ) : (
            recentAudit.map((entry, index) => (
              <div key={`${entry.atMs}-${index}`} className="row" style={{ minHeight: 0, padding: '6px 4px' }}>
                <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                  <div className="row-title" style={{ fontSize: 12.5 }}>
                    {actionLabel(entry.action)}
                    {entry.source && (
                      <>
                        {' · '}
                        <span style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }}>
                          {entry.source.split(/[\\/]/).pop()}
                        </span>
                      </>
                    )}
                  </div>
                  <div className="row-meta">
                    <span>{fmtDateTime(entry.atMs)}</span>
                    {entry.ok ? <span className="badge source">ok</span> : <span className="badge low">failed</span>}
                    {entry.encrypted && <span className="badge">encrypted</span>}
                    {entry.message && entry.message !== 'completed' && <span>{entry.message}</span>}
                  </div>
                </div>
              </div>
            ))
          )}
        </section>

        <section className="card">
          <h2>Restore requests</h2>
          <div className="help" style={{ marginBottom: 8 }}>
            {pendingRestores === 0
              ? 'No restore requests are pending or in flight.'
              : `${pendingRestores} restore request${pendingRestores === 1 ? '' : 's'} pending or in flight.`}
            {' '}The browser extension picks them up on its next poll.
          </div>
          {recentRequests.map(([id, action, status, error, doneMs]) => (
            <div key={id} className="row" style={{ minHeight: 0, padding: '6px 4px' }}>
              <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                <div className="row-title" style={{ fontSize: 12.5 }}>
                  #{id} · {requestLabel(action)}
                </div>
                <div className="row-meta">
                  <span className={`badge ${status === 'failed' ? 'low' : status === 'done' ? 'source' : ''}`}>{status}</span>
                  {doneMs && <span>{fmtDateTime(doneMs)}</span>}
                  {error && <span>{error}</span>}
                </div>
              </div>
            </div>
          ))}
        </section>
      </div>
    </div>
  );
}
